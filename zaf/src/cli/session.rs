//! A `zaf` typed in a planning session's shell (0.6.5 D39): a thin client. It holds no board or
//! forge key and runs nothing itself; with the session's socket and key in its environment it
//! sends the command line to the process that opened the session, over the broker's wire, and
//! prints the answer and exits with its code.

use std::ffi::OsString;
use std::io::{IsTerminal, Read, Write};
use std::path::PathBuf;

use crate::app::begin::tools::{SESSION_BROKER_VAR, SESSION_KEY_VAR};
use crate::app::broker::{BrokerClient, LaunchKey};
use crate::domain::Cancel;

/// The broker's client for this session, from `broker` (`ZAF_SESSION_BROKER`) and `key`
/// (`ZAF_SESSION_KEY`). None when neither is set: no session is above this process. One set
/// without the other, or a key that is not a key, is the reason every call is refused, never a
/// way back to running them here.
pub fn client(
    broker: Option<OsString>,
    key: Option<OsString>,
) -> Option<Result<BrokerClient, String>> {
    let (broker, key) = match (broker, key) {
        (None, None) => return None,
        (Some(broker), Some(key)) => (broker, key),
        _ => {
            return Some(Err(format!(
                "{SESSION_BROKER_VAR} and {SESSION_KEY_VAR} are set one without the other, so \
                 this session's tools cannot be reached"
            )));
        }
    };
    let key = key
        .to_str()
        .and_then(|text| text.parse::<LaunchKey>().ok())
        .ok_or_else(|| format!("{SESSION_KEY_VAR} is not a key"));
    Some(key.map(|key| BrokerClient::new(PathBuf::from(broker), key)))
}

/// The client of this process's environment.
pub fn from_environment() -> Option<Result<BrokerClient, String>> {
    client(
        std::env::var_os(SESSION_BROKER_VAR),
        std::env::var_os(SESSION_KEY_VAR),
    )
}

/// The verb and its arguments of the command line `args` (the program's name first): the
/// leading global flags move behind the verb, where the wire's server puts them back. None when
/// the line names no verb.
fn split(args: &[OsString]) -> Option<(String, Vec<String>)> {
    let words: Vec<String> = args
        .iter()
        .skip(1)
        .map(|word| word.to_string_lossy().into_owned())
        .collect();
    let at = words.iter().position(|word| !word.starts_with('-'))?;
    let mut rest: Vec<String> = words[..at].to_vec();
    rest.extend(words[at + 1..].iter().cloned());
    Some((words[at].clone(), rest))
}

/// Sends the command line `args` through `client` and prints the answer; the exit code is the
/// answer's.
pub fn forward(client: &Result<BrokerClient, String>, args: &[OsString]) -> u8 {
    let client = match client {
        Ok(client) => client,
        Err(reason) => {
            crate::eprintln_zaf!("zaf: {reason}");
            return 1;
        }
    };
    let Some((tool, rest)) = split(args) else {
        crate::eprintln_zaf!("zaf: name a verb to run");
        return 2;
    };
    let stdin = if std::io::stdin().is_terminal() {
        None
    } else {
        let mut text = String::new();
        std::io::stdin().read_to_string(&mut text).ok();
        (!text.is_empty()).then_some(text)
    };
    let outcome = client.send(&tool, rest, stdin, &Cancel::new());
    let _ = std::io::stdout().write_all(outcome.stdout.as_bytes());
    let _ = std::io::stderr().write_all(outcome.stderr.as_bytes());
    if !outcome.stderr.is_empty() && !outcome.stderr.ends_with('\n') {
        let _ = std::io::stderr().write_all(b"\n");
    }
    u8::try_from(outcome.exit).unwrap_or(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_verb_is_the_first_word_that_is_no_flag() {
        assert_eq!(
            split(&line(&["zaf", "--json", "board", "ready"])),
            Some((
                "board".to_owned(),
                vec!["--json".to_owned(), "ready".to_owned()]
            ))
        );
        assert_eq!(split(&line(&["zaf"])), None);
    }

    #[test]
    fn one_variable_without_the_other_refuses_and_none_is_no_session() {
        assert!(client(None, None).is_none());
        assert!(matches!(client(Some("/s".into()), None), Some(Err(_))));
        assert!(matches!(
            client(Some("/s".into()), Some("nope".into())),
            Some(Err(_))
        ));
    }
}
