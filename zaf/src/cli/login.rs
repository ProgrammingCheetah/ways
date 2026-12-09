//! `zaf login …`. `status` says when zaf's login was saved and when it ends (0.6.3 D56), from
//! [`crate::app::login::status`] alone, which holds no token.
//!
//! `save`: the Engineer types zaf's model token at their own terminal and zaf keeps it
//! (0.6.3 D56, D58). A thin front over [`crate::app::login`]: the token comes from the terminal
//! alone, never an argument or a pipe, unechoed, and is never printed. Exit 1 inside Claude Code
//! or with no terminal on stdin, before anything is read, and for what is no one token.

use std::io::BufRead;

use super::exit::{self, BACKEND, OK, REFUSED};
use super::hub::stty;
use super::seat::Seat;
use super::{Cli, LoginAction, json};
use crate::adapters::process;
use crate::app::login::{self, ModelLogin};
use crate::composition::Composition;
use crate::ports::PortError;

/// What `zaf login save` says at a seat that is not the Engineer's.
const NOT_THE_ENGINEERS_SEAT: &str = "refused inside Claude Code or with no terminal on stdin: the \
     token is the Engineer's; run `zaf login save` in a terminal of your own";

const PROMPT: &str = "Paste the token of `claude setup-token`, then Enter (it is not shown): ";

/// Why no token was read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoToken {
    /// Nothing was typed, or stdin ended.
    Empty,
    /// More than one word or line, or a hidden character: not one token.
    NotOne,
    /// The terminal's echo could not be turned off, so nothing was asked for.
    Echo,
    /// The terminal could not be read.
    Unread,
}

impl NoToken {
    fn says(self) -> (&'static str, u8) {
        match self {
            Self::Empty => ("no token was typed; nothing is saved", REFUSED),
            Self::NotOne => (
                "that is not one token on one line; nothing is saved",
                REFUSED,
            ),
            Self::Echo => (
                "cannot turn the terminal's echo off, so no token is asked for",
                BACKEND,
            ),
            Self::Unread => ("cannot read the terminal; nothing is saved", BACKEND),
        }
    }
}

/// Runs the verb.
pub fn run(cli: &Cli, action: &LoginAction) -> u8 {
    let path = cli.verb.path();
    match action {
        LoginAction::Status => {
            let composition = match Composition::discover_here() {
                Ok(composition) => composition,
                Err(error) => return exit::fail_composition(&path, &error),
            };
            match login::status(&composition) {
                Ok(held) => {
                    let status = Status::of(held);
                    if cli.json {
                        json::or_say(json::print_json(&status));
                    } else {
                        println!("{}", status.says());
                    }
                    OK
                }
                Err(error) => exit::fail(&path, &error),
            }
        }
        LoginAction::Save => {
            let keeper = || {
                let composition = Composition::discover_here()
                    .map_err(|error| exit::fail_composition(&path, &error))?;
                Ok(move |token: &str| login::save(&composition, token))
            };
            save(&path, cli.json, Seat::here(), keeper, from_terminal)
        }
    }
}

/// What `zaf login status` gives of the login zaf holds: both times in UTC, neither with no login.
#[derive(Debug, serde::Serialize)]
struct Status {
    saved_at: Option<String>,
    ends_at: Option<String>,
}

impl Status {
    fn of(held: Option<ModelLogin>) -> Self {
        let utc = |at| humantime::format_rfc3339_seconds(at).to_string();
        Self {
            saved_at: held.map(|held| utc(held.saved_at)),
            ends_at: held.map(|held| utc(held.ends_at())),
        }
    }

    /// The line without `--json`.
    fn says(&self) -> String {
        match (&self.saved_at, &self.ends_at) {
            (Some(saved_at), Some(ends_at)) => {
                format!("saved {saved_at}, ends about {ends_at}")
            }
            _ => "no login: run `zaf login save`".to_owned(),
        }
    }
}

/// Saves what `read` takes from the terminal through what `keeper` opens. The seat is judged
/// first, and `keeper` is opened before the token is asked for, so no token is typed for nothing.
fn save<K>(
    path: &str,
    json: bool,
    seat: Seat,
    keeper: impl FnOnce() -> Result<K, u8>,
    read: impl FnOnce() -> Result<String, NoToken>,
) -> u8
where
    K: FnOnce(&str) -> Result<ModelLogin, PortError>,
{
    if seat.refuses_the_engineers_word() {
        crate::eprintln_zaf!("zaf {path}: {NOT_THE_ENGINEERS_SEAT}");
        return REFUSED;
    }
    let keep = match keeper() {
        Ok(keep) => keep,
        Err(code) => return code,
    };
    let token = match read() {
        Ok(token) => token,
        Err(none) => {
            let (says, code) = none.says();
            crate::eprintln_zaf!("zaf {path}: {says}");
            return code;
        }
    };
    match keep(&token) {
        Ok(_) => {
            if json {
                json::or_say(json::print_json(&serde_json::json!({ "saved": true })));
            } else {
                println!("saved");
            }
            OK
        }
        Err(error) => exit::fail(path, &error),
    }
}

/// The token typed at this process's terminal, with the echo off while it is typed.
fn from_terminal() -> Result<String, NoToken> {
    let settings = stty(&["-g"])
        .filter(|settings| !settings.is_empty())
        .ok_or(NoToken::Echo)?;
    stty(&["-echo"]).ok_or(NoToken::Echo)?;
    eprint!("{PROMPT}");
    let token = token_from(&mut std::io::stdin().lock(), process::typed_waiting);
    // What is left of a longer paste must not reach the shell, which would run and keep it.
    process::flush_typed();
    let _ = stty(&[&settings]);
    eprintln!();
    token
}

/// The one token on the next line of `input`; `queued` says whether more was pasted behind it.
fn token_from(input: &mut impl BufRead, queued: impl FnOnce() -> bool) -> Result<String, NoToken> {
    let mut line = String::new();
    input.read_line(&mut line).map_err(|_| NoToken::Unread)?;
    let token = line.trim();
    if queued() {
        return Err(NoToken::NotOne);
    }
    if token.is_empty() {
        return Err(NoToken::Empty);
    }
    if !token.chars().all(|c| c.is_ascii_graphic()) {
        return Err(NoToken::NotOne);
    }
    Ok(token.to_owned())
}

#[cfg(test)]
mod tests;
