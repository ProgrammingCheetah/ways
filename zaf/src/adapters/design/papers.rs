//! The release's papers as a second design source.
//!
//! A brief's `papers/` (in the instance's briefs folder, or the Bookkeeper's run folder) holds the
//! staged papers (`papers.stage`): `objectives.md`, `design.md`. Each file `<name>.md` is the page
//! `release-<name>`, always `current`: a staged paper is signed, or it is not there.
//! [`WithPapers`] puts this source behind the project's own, so the keeper and the brief read both
//! through the one design port.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::domain::{PageId, PageStatus};
use crate::ports::{Design, Page, PortError};

/// What every paper's page id starts with.
const ID_PREFIX: &str = "release-";

/// The staged papers' extension.
const EXTENSION: &str = "md";

/// The pages of a staged `papers/` folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PapersDesign {
    dir: PathBuf,
}

impl PapersDesign {
    /// A source over the staged papers' folder; a folder that is not there holds no page.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// The pages' ids and files, in id order.
    fn files(&self) -> Result<Vec<(PageId, PathBuf)>, PortError> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(self.io_error(&self.dir, &error)),
        };
        let mut files = Vec::new();
        for entry in entries {
            let path = entry
                .map_err(|error| self.io_error(&self.dir, &error))?
                .path();
            let id = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|_| path.extension().is_some_and(|ext| ext == EXTENSION))
                .filter(|_| path.is_file())
                .and_then(|stem| PageId::from_str(&format!("{ID_PREFIX}{stem}")).ok());
            if let Some(id) = id {
                files.push((id, path));
            }
        }
        files.sort();
        Ok(files)
    }

    fn io_error(&self, path: &Path, error: &io::Error) -> PortError {
        PortError::Backend(format!("staged papers {}: {error}", path.display()))
    }

    fn title(id: &PageId) -> String {
        let name = id.as_ref().strip_prefix(ID_PREFIX).unwrap_or(id.as_ref());
        format!("Release {name}")
    }
}

impl Design for PapersDesign {
    fn page(&self, id: &PageId) -> Result<Page, PortError> {
        let (_, path) = self
            .files()?
            .into_iter()
            .find(|(known, _)| known == id)
            .ok_or_else(|| PortError::NotFound(format!("page {id}")))?;
        let text = fs::read_to_string(&path).map_err(|error| self.io_error(&path, &error))?;
        Ok(Page {
            id: id.clone(),
            title: Self::title(id),
            status: PageStatus::Current,
            text,
        })
    }

    fn search(&self, query: &str) -> Result<Vec<PageId>, PortError> {
        if query.trim().is_empty() {
            return Err(PortError::Rejected("an empty search query".to_owned()));
        }
        let needle = query.to_lowercase();
        let mut hits = Vec::new();
        for (id, path) in self.files()? {
            let text = fs::read_to_string(&path).map_err(|error| self.io_error(&path, &error))?;
            if text
                .lines()
                .any(|line| line.to_lowercase().contains(&needle))
            {
                hits.push(id);
            }
        }
        Ok(hits)
    }

    fn status(&self, id: &PageId) -> Result<PageStatus, PortError> {
        self.files()?
            .iter()
            .any(|(known, _)| known == id)
            .then_some(PageStatus::Current)
            .ok_or_else(|| PortError::NotFound(format!("page {id}")))
    }

    fn index(&self) -> Result<Vec<(PageId, PageStatus, String)>, PortError> {
        Ok(self
            .files()?
            .into_iter()
            .map(|(id, _)| {
                let title = Self::title(&id);
                (id, PageStatus::Current, title)
            })
            .collect())
    }
}

/// A design source with the release's papers behind it: the project's pages first, the papers'
/// for an id the project does not hold. Any other failure of the first is its own.
pub struct WithPapers {
    pages: Box<dyn Design>,
    papers: PapersDesign,
}

impl WithPapers {
    /// `pages` with `papers` behind it.
    pub fn new(pages: Box<dyn Design>, papers: PapersDesign) -> Self {
        Self { pages, papers }
    }
}

impl Design for WithPapers {
    fn page(&self, id: &PageId) -> Result<Page, PortError> {
        match self.pages.page(id) {
            Err(PortError::NotFound(_)) => self.papers.page(id),
            other => other,
        }
    }

    fn search(&self, query: &str) -> Result<Vec<PageId>, PortError> {
        let mut hits = self.pages.search(query)?;
        for id in self.papers.search(query)? {
            if !hits.contains(&id) {
                hits.push(id);
            }
        }
        hits.sort();
        Ok(hits)
    }

    fn status(&self, id: &PageId) -> Result<PageStatus, PortError> {
        match self.pages.status(id) {
            Err(PortError::NotFound(_)) => self.papers.status(id),
            other => other,
        }
    }

    fn index(&self) -> Result<Vec<(PageId, PageStatus, String)>, PortError> {
        let mut entries = self.pages.index()?;
        for entry in self.papers.index()? {
            if !entries.iter().any(|(id, ..)| *id == entry.0) {
                entries.push(entry);
            }
        }
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        Ok(entries)
    }
}

#[cfg(test)]
mod tests;
