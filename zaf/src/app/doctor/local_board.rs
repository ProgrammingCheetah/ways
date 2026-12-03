//! The board on disk's lines (0.6.1 D4): its folder can be made and written, and without
//! `[container]` its trust is advisory. It is reached with no token and no network, so it has no
//! backend lines of its own beyond the trusted logins every board answers.

use std::path::{Path, PathBuf};

use super::creatable;
use super::paint::{bold, piece};
use crate::domain::screen::{Line, Meaning};

/// A `[board] kind = "local"` board's folder, and whether the build runs its instances in a
/// container.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LocalBoardCheck {
    /// The board's folder, `<state>/board`.
    pub folder: PathBuf,
    /// Whether the folder is, or could be made under, a writable folder; a failure fails the
    /// report.
    pub ok: bool,
    /// Whether `[container]` is set. Without it an instance's tests run as the Engineer's user and
    /// could write the folder, so the board's trust is advisory: a warning, never a failure.
    pub contained: bool,
}

/// The board on disk at `folder`, checked; `contained` is whether the manifest sets `[container]`.
pub fn check(folder: &Path, contained: bool) -> LocalBoardCheck {
    LocalBoardCheck {
        folder: folder.to_owned(),
        ok: creatable(folder),
        contained,
    }
}

impl LocalBoardCheck {
    /// Its lines, each with whether it fails the report: the folder's, then the advisory warning
    /// when there is no container.
    pub fn painted(&self) -> Vec<(bool, Line)> {
        let shown = self.folder.display().to_string();
        let folder = if self.ok {
            vec![
                bold("board folder: "),
                piece(Meaning::Done, "ok"),
                bold(format!(" ({shown})")),
            ]
        } else {
            vec![piece(
                Meaning::Failed,
                format!("board folder failed: {shown} cannot be made or written"),
            )]
        };
        let mut lines = vec![(!self.ok, folder)];
        if !self.contained {
            lines.push((
                false,
                vec![
                    bold("board trust: "),
                    piece(Meaning::Waiting, "advisory (warning)"),
                    piece(
                        Meaning::Dim,
                        format!(
                            ": without [container] an instance's tests run as your user and \
                             could write {shown}"
                        ),
                    ),
                ],
            ));
        }
        lines
    }
}
