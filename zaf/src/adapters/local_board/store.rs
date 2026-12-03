//! The tickets of the board on disk: a folder per ticket, its changes numbered files that are
//! only ever added and replayed in order (0.6.1 D4, I2).
//!
//! Under the store's folder, `tickets/<n>/` is a ticket, its number taken by `mkdir`: a number
//! someone else took first moves the writer to the next. In it, each change is a file
//! `NNNN-<kind>.md`, made whole and then linked to its name, which fails when the name is taken,
//! so the writer moves to the next number; a reader never sees half a change, and two writers
//! never lose one. A name is exclusive only as a whole, so two writers of different kinds could
//! both link the same number: the number is worked out and linked under an OS lock on the
//! ticket's `.lock`, released when the writer ends, even by a crash. Nothing is rewritten, and
//! nothing that can be worked out is stored.
//!
//! The text of a change is [`super::change`]'s; this module knows only the files.
//!
//! In 0.6.1's plan, [`TicketStore`]'s signature is `board.local-store`, and this module, its
//! body, is `board-store.working`: the working store the local board waits for.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ports::PortError;

pub use super::change::{Change, ChangeError, ChangeKind, CloseReason, Label};

/// A ticket's number on the board on disk, the `<n>` of `tickets/<n>/`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    derive_more::From,
    derive_more::Display,
)]
pub struct TicketNumber(u64);

impl TicketNumber {
    /// The number itself.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A change's number within its ticket, the `NNNN` of `NNNN-<kind>.md`.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    derive_more::From,
    derive_more::Display,
)]
pub struct ChangeNumber(u32);

impl ChangeNumber {
    /// The number itself.
    pub fn get(self) -> u32 {
        self.0
    }
}

/// The tickets under one folder.
#[derive(Debug)]
pub struct TicketStore {
    /// `<dir>/tickets`, which holds a folder per ticket.
    tickets: PathBuf,
}

impl TicketStore {
    /// The store under `dir`, its `tickets` folder made if it is not there.
    pub fn open(dir: &Path) -> Result<Self, PortError> {
        let tickets = dir.join("tickets");
        fs::create_dir_all(&tickets).map_err(|error| failed("make", &tickets, &error))?;
        Ok(Self { tickets })
    }

    /// Opens a new ticket with `change`, its `open` change, and returns its number. A change of
    /// any other kind opens no ticket.
    pub fn open_ticket(&self, change: &Change) -> Result<TicketNumber, PortError> {
        if !matches!(change.kind, ChangeKind::Open { .. }) {
            return Err(PortError::Rejected(format!(
                "a ticket opens with an `open` change, not a `{}`",
                change.kind.name()
            )));
        }
        let mut number = self.last_ticket()?.map_or(1, |last| last.get() + 1);
        let folder = loop {
            let folder = self.folder(TicketNumber(number));
            match fs::create_dir(&folder) {
                Ok(()) => break folder,
                // Another writer took this number first: take the next.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => number += 1,
                Err(error) => return Err(failed("make", &folder, &error)),
            }
        };
        write(&folder, change)?;
        Ok(TicketNumber(number))
    }

    /// Adds `change` to `ticket` and returns its number. An `open` is a ticket's first change
    /// only, and a ticket that is not there takes none.
    pub fn add(&self, ticket: TicketNumber, change: &Change) -> Result<ChangeNumber, PortError> {
        if matches!(change.kind, ChangeKind::Open { .. }) {
            return Err(PortError::Rejected(format!(
                "ticket {ticket} is open already; an `open` opens a new one"
            )));
        }
        let folder = self.folder(ticket);
        if !folder.is_dir() {
            return Err(PortError::NotFound(format!("ticket {ticket}")));
        }
        write(&folder, change)
    }

    /// `ticket`'s changes, in number order. A file whose name is not a change's is passed over;
    /// a change that does not read, or two changes of one number, is the ticket's error.
    pub fn replay(&self, ticket: TicketNumber) -> Result<Vec<Change>, PortError> {
        let folder = self.folder(ticket);
        let files = changes(&folder).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => PortError::NotFound(format!("ticket {ticket}")),
            _ => failed("read", &folder, &error),
        })?;
        files
            .into_values()
            .map(|(kind, path)| {
                let text =
                    fs::read_to_string(&path).map_err(|error| failed("read", &path, &error))?;
                Change::parse(&kind, &text).map_err(|error| unreadable(&path, &error))
            })
            .collect()
    }

    /// Every ticket number taken, in order. A number whose `open` is not written yet is
    /// listed too, and replays to no changes.
    pub fn tickets(&self) -> Result<Vec<TicketNumber>, PortError> {
        let entries =
            fs::read_dir(&self.tickets).map_err(|error| failed("read", &self.tickets, &error))?;
        let mut numbers = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| failed("read", &self.tickets, &error))?;
            let number = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok());
            numbers.extend(number.map(TicketNumber));
        }
        numbers.sort_unstable();
        Ok(numbers)
    }

    /// The highest ticket number taken, if any.
    fn last_ticket(&self) -> Result<Option<TicketNumber>, PortError> {
        Ok(self.tickets()?.last().copied())
    }

    /// `ticket`'s folder.
    fn folder(&self, ticket: TicketNumber) -> PathBuf {
        self.tickets.join(ticket.to_string())
    }
}

/// The changes in `folder` by number: each one's kind and file. A name that is not
/// `NNNN-<kind>.md`, and anything that is not a plain file, is passed over.
fn changes(folder: &Path) -> io::Result<BTreeMap<ChangeNumber, (String, PathBuf)>> {
    let mut changes = BTreeMap::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        // A link could point anywhere; the store makes none.
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let Some((number, kind)) = name.to_str().and_then(file_name) else {
            continue;
        };
        if changes
            .insert(number, (kind.to_owned(), entry.path()))
            .is_some()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("two changes are numbered {number}"),
            ));
        }
    }
    Ok(changes)
}

/// The number and kind a change's file name `NNNN-<kind>.md` gives.
fn file_name(name: &str) -> Option<(ChangeNumber, &str)> {
    let (number, kind) = name.strip_suffix(".md")?.split_once('-')?;
    let plain = |text: &str, test: fn(char) -> bool| !text.is_empty() && text.chars().all(test);
    if !plain(number, |c| c.is_ascii_digit()) || !plain(kind, |c| c.is_ascii_lowercase()) {
        return None;
    }
    Some((ChangeNumber(number.parse().ok()?), kind))
}

/// Adds `change` to the ticket in `folder` as its next file and returns its number: the change
/// is written whole to a file of its own, then linked to the first free `NNNN-<kind>.md`.
fn write(folder: &Path, change: &Change) -> Result<ChangeNumber, PortError> {
    let draft = draft(folder, change)?;
    let numbered = lock(folder).and_then(|_lock| link(folder, change, &draft));
    // The draft has done its work whether or not the link was made; one left behind by a
    // failure here is a dot file, which a replay passes over.
    let _ = fs::remove_file(&draft);
    numbered
}

/// Writes `change` whole to a new dot file in `folder` and returns its path.
fn draft(folder: &Path, change: &Change) -> Result<PathBuf, PortError> {
    /// Tells apart the drafts of one process.
    static DRAFTS: AtomicU64 = AtomicU64::new(0);
    let text = change.render();
    loop {
        let path = folder.join(format!(
            ".draft-{}-{}",
            std::process::id(),
            DRAFTS.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => file,
            // Left by an earlier process of the same id.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(failed("make", &path, &error)),
        };
        let written = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all());
        if let Err(error) = written {
            let _ = fs::remove_file(&path);
            return Err(failed("write", &path, &error));
        }
        return Ok(path);
    }
}

/// Takes the OS lock on the ticket in `folder`, its `.lock` made when missing; held until the
/// file it answers drops. A dot file, which a replay passes over.
fn lock(folder: &Path) -> Result<fs::File, PortError> {
    let at = folder.join(LOCK);
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&at)
        .map_err(|error| failed("make", &at, &error))?;
    file.lock().map_err(|error| failed("lock", &at, &error))?;
    Ok(file)
}

/// The file in a ticket's folder whose OS lock its writers number their changes under.
const LOCK: &str = ".lock";

/// Links `draft` to the first free number after the ticket's last change, under the ticket's
/// lock: a name taken anyway, by a person writing by hand, moves this one to the next.
fn link(folder: &Path, change: &Change, draft: &Path) -> Result<ChangeNumber, PortError> {
    let taken = changes(folder).map_err(|error| failed("read", folder, &error))?;
    let mut number = taken.keys().next_back().map_or(1, |last| last.get() + 1);
    loop {
        let path = folder.join(format!("{number:04}-{}.md", change.kind.name()));
        match fs::hard_link(draft, &path) {
            Ok(()) => return Ok(ChangeNumber(number)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                number = number.checked_add(1).ok_or_else(|| {
                    PortError::Rejected(format!("{} has no number left", folder.display()))
                })?;
            }
            Err(error) => return Err(failed("make", &path, &error)),
        }
    }
}

/// A file-system call on `path` that failed.
fn failed(what: &str, path: &Path, error: &io::Error) -> PortError {
    PortError::Backend(format!(
        "the board on disk could not {what} {}: {error}",
        path.display()
    ))
}

/// A change in `path` that does not read.
fn unreadable(path: &Path, error: &ChangeError) -> PortError {
    PortError::Backend(format!(
        "the board on disk holds a change that does not read, {}: {error}",
        path.display()
    ))
}

#[cfg(test)]
mod tests;
