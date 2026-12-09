//! What Pretty's pack (`zaf brief --phase pretty`, 0.6.3 D62) adds to today's pack: the slice's
//! diff against its base, written to a file beside the pack, the division page `[pretty] page`
//! names, in full, and Pretty's one brief asset (`assets/pretty-brief.md`).
//!
//! No pull request exists before `publish`, so the diff is read through the VCS port in the
//! slice's workspace, as `zaf changes` reads it. The release's papers stand in the pack already
//! (`## Release papers`); nothing here repeats them.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use super::BriefError;
use crate::domain::{PageId, TicketId};
use crate::ports::{BaseName, Design, PortError, Vcs};

/// Pretty's brief: what to review against, where to write the review, and what to run.
pub const PRETTY_BRIEF: &str = include_str!("../../../assets/spawn/pretty-brief.md");

/// Where the slice is, what it merges into and which page Pretty reads.
#[derive(Clone, Copy)]
pub struct PrettyView<'a> {
    /// The slice's workspace; `None` when no record holds, and then the pack says the diff
    /// cannot be read.
    pub workspace: Option<&'a Path>,
    /// The base the task merges into.
    pub base: &'a BaseName,
    /// The VCS that reads the workspace's change.
    pub vcs: &'a dyn Vcs,
    /// `[pretty] page`: the id of the division page.
    pub page: &'a str,
}

/// The diff file's name for a task, beside its pack.
pub(super) fn diff_path(dir: &Path, task: TicketId) -> PathBuf {
    dir.join(format!("diff-{}.patch", task.get()))
}

/// The `## Pretty`, `## Diff` and `## Division page` sections; the diff is written to `dir`.
pub(super) fn sections(
    view: &PrettyView<'_>,
    design: Option<&dyn Design>,
    dir: &Path,
    task: TicketId,
) -> Result<String, BriefError> {
    let mut text = String::new();
    writeln!(text, "## Pretty\n\n{}\n", PRETTY_BRIEF.trim_end()).expect("string write");

    writeln!(text, "## Diff\n").expect("string write");
    let file = diff_path(dir, task);
    match view.workspace {
        None => writeln!(
            text,
            "No workspace is recorded for the task, so its diff cannot be read.\n"
        ),
        Some(workspace) => {
            let stat = view
                .vcs
                .diff_stat(workspace, view.base)
                .map_err(BriefError::Vcs)?;
            let mut patch = String::new();
            for entry in &stat.files {
                let hunks = view
                    .vcs
                    .diff_hunks(workspace, view.base, &entry.path)
                    .map_err(BriefError::Vcs)?;
                writeln!(patch, "{}\n", hunks.trim_end()).expect("string write");
            }
            fs::write(&file, &patch).map_err(|source| BriefError::Write {
                path: file.clone(),
                source,
            })?;
            writeln!(
                text,
                "The slice's change against {}, in `{}`:\n\n```\n{}```\n",
                view.base,
                file.display(),
                stat
            )
        }
    }
    .expect("string write");

    writeln!(text, "## Division page\n").expect("string write");
    let page = match (design, view.page.parse::<PageId>()) {
        (None, _) => Err("the project declares no design source".to_owned()),
        (Some(_), Err(_)) => Err(format!("`{}` is not a page id", view.page)),
        (Some(design), Ok(id)) => match design.page(&id) {
            Ok(page) => Ok(page),
            Err(PortError::NotFound(_)) => Err(format!(
                "the design source holds no page `{}` (`[pretty] page`)",
                view.page
            )),
            Err(other) => return Err(BriefError::Design(other)),
        },
    };
    match page {
        Ok(page) => writeln!(
            text,
            "### {} {} ({})\n\n{}\n",
            page.id,
            page.title,
            page.status,
            page.text.trim_end()
        ),
        Err(reason) => writeln!(text, "No division page: {reason}.\n"),
    }
    .expect("string write");
    Ok(text)
}
