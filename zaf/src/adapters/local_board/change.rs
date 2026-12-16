//! One change to a ticket on the board on disk, as its file holds it (0.6.1 D4, I2): a TOML
//! header between `+++` lines (`author`, `instance` when through the broker, `at`, then the
//! fields of its kind), then the body.
//!
//! This module knows the file's text and nothing of the file system: [`Change::render`] writes
//! it and [`Change::parse`] reads it back into its typed header, once, at the edge. The kind
//! is the file name's, `NNNN-<kind>.md`, which [`ChangeKind::name`] gives and the store keeps.
//!
//! The stored shape is a one-way door: renaming a kind or a header key breaks every stored
//! board.

use std::time::{Duration, SystemTime};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use super::author::Authored;
use super::store::TicketNumber;
use crate::domain::{Instance, InstanceName, Login, TicketTitle, TicketType};
use crate::newtype::text_newtype;

text_newtype! {
    /// A label on a ticket of the board on disk (`ready`, `group:<name>`), as it is written.
    Label
}

/// How a ticket was closed, the `reason` of its `close` change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CloseReason {
    /// Its work is done.
    Done,
    /// Closed without its work, `not-planned`.
    NotPlanned,
}

/// What a change does to its ticket, with the fields its header carries. Its name is the
/// `<kind>` of its file name ([`ChangeKind::name`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeKind {
    /// Opens the ticket: `type`, `title`, the parent `epic` and `labels`; the body is its body.
    Open {
        /// Its type, `type`; none for an untyped ticket (an epic, a question), whose header
        /// carries no `type`.
        kind: Option<TicketType>,
        /// Its title.
        title: TicketTitle,
        /// The epic it belongs to, if any.
        epic: Option<TicketNumber>,
        /// The labels it opens with.
        labels: Vec<Label>,
    },
    /// Changes its labels: those it gains, `add`, and those it loses, `remove`.
    Label {
        /// The labels it gains.
        add: Vec<Label>,
        /// The labels it loses.
        remove: Vec<Label>,
    },
    /// Edits its body; the change's body is the new one. `title` is the new title, when it
    /// changes that too.
    Edit {
        /// The title it takes, if the edit replaces it.
        title: Option<TicketTitle>,
    },
    /// A comment, the body.
    Comment,
    /// An instance's status report, the body; the latest of a `reporter` stands.
    Report {
        /// The instance the report is of.
        reporter: Instance,
    },
    /// A claim by `holder`.
    Claim {
        /// The instance that claims it.
        holder: Instance,
    },
    /// A claim's heartbeat, by its `holder`.
    Heartbeat {
        /// The instance that holds the claim.
        holder: Instance,
    },
    /// A claim given back by its `holder`.
    Release {
        /// The instance that held the claim.
        holder: Instance,
    },
    /// Closes it, for a `reason`.
    Close {
        /// Done or not planned.
        reason: CloseReason,
    },
    /// The Engineer's ruling on a question, the body.
    Ruling,
    /// The Engineer's signature on an epic.
    Sign,
}

impl ChangeKind {
    /// The kind's name, the `<kind>` of its file name.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Label { .. } => "label",
            Self::Edit { .. } => "edit",
            Self::Comment => "comment",
            Self::Report { .. } => "report",
            Self::Claim { .. } => "claim",
            Self::Heartbeat { .. } => "heartbeat",
            Self::Release { .. } => "release",
            Self::Close { .. } => "close",
            Self::Ruling => "ruling",
            Self::Sign => "sign",
        }
    }
}

/// One change to a ticket: one file, its header and its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Who wrote it: the header's `author`, and `instance` when through the broker.
    pub authored: Authored,
    /// When it was written: the header's `at`, kept to the second.
    pub at: SystemTime,
    /// What it does.
    pub kind: ChangeKind,
    /// The text after the header.
    pub body: String,
}

/// Why a change's text does not read as a change.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChangeError {
    /// The file name's kind is none of the eleven.
    #[error("no change is of kind `{0}`")]
    UnknownKind(String),
    /// The text does not open with a `+++` line.
    #[error("the header does not open with a `+++` line")]
    NoHeader,
    /// No `+++` line closes the header.
    #[error("no `+++` line closes the header")]
    Unclosed,
    /// The header is not TOML, or not the fields of its kind.
    #[error("the header does not read: {0}")]
    Header(String),
    /// `at` is not a date and time with an offset.
    #[error("`at` is not a date and time with an offset: {0}")]
    At(String),
}

/// The line that opens and closes a header.
const FENCE: &str = "+++";

impl Change {
    /// The change as its file holds it.
    pub fn render(&self) -> String {
        let common = Common {
            author: self.authored.login.as_str().to_owned(),
            instance: self
                .authored
                .instance
                .as_ref()
                .map(|name| name.as_str().to_owned()),
            at: at_to_toml(self.at),
        };
        let fields = match &self.kind {
            ChangeKind::Open {
                kind,
                title,
                epic,
                labels,
            } => to_toml(&OpenFields {
                kind: kind.as_ref().map(|kind| kind.as_str().to_owned()),
                title: title.as_str().to_owned(),
                epic: epic.map(|epic| epic.get()),
                labels: texts(labels),
            }),
            ChangeKind::Label { add, remove } => to_toml(&LabelFields {
                add: texts(add),
                remove: texts(remove),
            }),
            ChangeKind::Report { reporter } => to_toml(&ReporterFields {
                reporter: reporter.to_string(),
            }),
            ChangeKind::Claim { holder }
            | ChangeKind::Heartbeat { holder }
            | ChangeKind::Release { holder } => to_toml(&HolderFields {
                holder: holder.to_string(),
            }),
            ChangeKind::Close { reason } => to_toml(&CloseFields { reason: *reason }),
            ChangeKind::Edit { title } => to_toml(&EditFields {
                title: title.as_ref().map(|title| title.as_str().to_owned()),
            }),
            ChangeKind::Comment | ChangeKind::Ruling | ChangeKind::Sign => String::new(),
        };
        format!(
            "{FENCE}\n{}{fields}{FENCE}\n{}",
            to_toml(&common),
            self.body
        )
    }

    /// Reads `text`, the file of a change of kind `kind` (its file name's), into its typed
    /// header and its body. A header key its kind does not carry is refused.
    pub fn parse(kind: &str, text: &str) -> Result<Self, ChangeError> {
        let (header, body) = split(text)?;
        let mut table: toml::Table =
            toml::from_str(header).map_err(|error| ChangeError::Header(error.to_string()))?;
        let author = take_string(&mut table, "author")?
            .ok_or_else(|| ChangeError::Header("no `author`".to_owned()))?;
        let instance = take_string(&mut table, "instance")?;
        let at = match table.remove("at") {
            Some(toml::Value::Datetime(at)) => at_from_toml(&at)?,
            Some(other) => return Err(ChangeError::At(other.to_string())),
            None => return Err(ChangeError::Header("no `at`".to_owned())),
        };
        let kind = match kind {
            "open" => {
                let fields: OpenFields = fields(table)?;
                ChangeKind::Open {
                    kind: fields.kind.map(TicketType::from),
                    title: TicketTitle::from(fields.title),
                    epic: fields.epic.map(TicketNumber::from),
                    labels: labels(fields.labels),
                }
            }
            "label" => {
                let fields: LabelFields = fields(table)?;
                ChangeKind::Label {
                    add: labels(fields.add),
                    remove: labels(fields.remove),
                }
            }
            "edit" => {
                let fields: EditFields = fields(table)?;
                ChangeKind::Edit {
                    title: fields.title.map(TicketTitle::from),
                }
            }
            "comment" => none(table, ChangeKind::Comment)?,
            "report" => {
                let fields: ReporterFields = fields(table)?;
                ChangeKind::Report {
                    reporter: instance_of(&fields.reporter)?,
                }
            }
            "claim" | "heartbeat" | "release" => {
                let fields: HolderFields = fields(table)?;
                let holder = instance_of(&fields.holder)?;
                match kind {
                    "claim" => ChangeKind::Claim { holder },
                    "heartbeat" => ChangeKind::Heartbeat { holder },
                    _ => ChangeKind::Release { holder },
                }
            }
            "close" => {
                let fields: CloseFields = fields(table)?;
                ChangeKind::Close {
                    reason: fields.reason,
                }
            }
            "ruling" => none(table, ChangeKind::Ruling)?,
            "sign" => none(table, ChangeKind::Sign)?,
            other => return Err(ChangeError::UnknownKind(other.to_owned())),
        };
        Ok(Self {
            authored: Authored {
                login: Login::from(author),
                instance: instance.map(InstanceName::from),
            },
            at,
            kind,
            body: body.to_owned(),
        })
    }
}

/// The keys every change carries.
#[derive(Serialize)]
struct Common {
    author: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    instance: Option<String>,
    at: toml::value::Datetime,
}

/// The fields of an `open`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenFields {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    epic: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    labels: Vec<String>,
}

/// The fields of an `edit`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EditFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
}

/// The fields of a `label`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LabelFields {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    add: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    remove: Vec<String>,
}

/// The fields of a `report`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ReporterFields {
    reporter: String,
}

/// The fields of a `claim`, a `heartbeat` and a `release`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct HolderFields {
    holder: String,
}

/// The fields of a `close`.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseFields {
    reason: CloseReason,
}

/// The header's text and the body of `text`: the lines between the opening `+++` line and the
/// next, and everything after that line. A `\r\n` line end reads as `\n`.
fn split(text: &str) -> Result<(&str, &str), ChangeError> {
    let rest = text
        .strip_prefix(FENCE)
        .and_then(|rest| {
            rest.strip_prefix('\n')
                .or_else(|| rest.strip_prefix("\r\n"))
        })
        .ok_or(ChangeError::NoHeader)?;
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\n', '\r']) == FENCE {
            return Ok((&rest[..offset], &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    Err(ChangeError::Unclosed)
}

/// `value` as TOML lines, each ending in a newline; an empty table is no lines.
fn to_toml<T: Serialize>(value: &T) -> String {
    // The shapes above are plain keys of strings, numbers, dates and string lists, which TOML
    // always holds.
    toml::to_string(value).expect("a change's header is TOML")
}

/// The string at `key`, taken out of `table`.
fn take_string(table: &mut toml::Table, key: &str) -> Result<Option<String>, ChangeError> {
    match table.remove(key) {
        None => Ok(None),
        Some(toml::Value::String(text)) => Ok(Some(text)),
        Some(other) => Err(ChangeError::Header(format!(
            "`{key}` is not a string: {other}"
        ))),
    }
}

/// The rest of the header, `table`, as the fields of its kind.
fn fields<T: DeserializeOwned>(table: toml::Table) -> Result<T, ChangeError> {
    T::deserialize(toml::Value::Table(table))
        .map_err(|error| ChangeError::Header(error.to_string()))
}

/// `kind`, a kind that carries no fields, when the rest of the header, `table`, is empty.
fn none(table: toml::Table, kind: ChangeKind) -> Result<ChangeKind, ChangeError> {
    match table.keys().next() {
        None => Ok(kind),
        Some(key) => Err(ChangeError::Header(format!(
            "a `{}` carries no `{key}`",
            kind.name()
        ))),
    }
}

/// The instance `text` names, as `<role> instance <n> on #<epic>`.
fn instance_of(text: &str) -> Result<Instance, ChangeError> {
    text.parse()
        .map_err(|_| ChangeError::Header(format!("`{text}` names no instance")))
}

/// The texts of `labels`.
fn texts(labels: &[Label]) -> Vec<String> {
    labels
        .iter()
        .map(|label| label.as_str().to_owned())
        .collect()
}

/// `texts` as labels.
fn labels(texts: Vec<String>) -> Vec<Label> {
    texts.into_iter().map(Label::from).collect()
}

/// `at` as a TOML date and time in UTC, to the second.
fn at_to_toml(at: SystemTime) -> toml::value::Datetime {
    humantime::format_rfc3339_seconds(at)
        .to_string()
        .parse()
        .expect("an RFC 3339 time is a TOML date and time")
}

/// The time `at` names. It must carry a date, a time and an offset (`Z` or `±HH:MM`); a time
/// with no offset names no one moment.
fn at_from_toml(at: &toml::value::Datetime) -> Result<SystemTime, ChangeError> {
    let text = at.to_string();
    let refused = || ChangeError::At(text.clone());
    // The local time, and how far it is ahead of UTC (`+HH:MM`) or behind it (`-HH:MM`).
    let (local, offset, behind) = if let Some(local) = text.strip_suffix('Z') {
        (local, Duration::ZERO, false)
    } else {
        let split = text.len().checked_sub(6).ok_or_else(refused)?;
        let (local, offset) = text.split_at_checked(split).ok_or_else(refused)?;
        let behind = match offset.get(..1) {
            Some("+") => false,
            Some("-") => true,
            _ => return Err(refused()),
        };
        let (hours, minutes) = offset[1..].split_once(':').ok_or_else(refused)?;
        let hours: u64 = hours.parse().map_err(|_| refused())?;
        let minutes: u64 = minutes.parse().map_err(|_| refused())?;
        (
            local,
            Duration::from_secs(hours * 3600 + minutes * 60),
            behind,
        )
    };
    if !local.contains('T') {
        return Err(refused());
    }
    let local = humantime::parse_rfc3339_weak(local).map_err(|_| refused())?;
    let utc = if behind {
        local.checked_add(offset)
    } else {
        local.checked_sub(offset)
    };
    utc.ok_or_else(refused)
}

#[cfg(test)]
mod tests;
