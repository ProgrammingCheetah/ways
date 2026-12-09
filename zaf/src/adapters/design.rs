//! The directory design source: Markdown pages beside an index file.
//!
//! Serves both the `repo-dir` kind (a folder in the code repository) and the
//! `git-sibling` kind (a folder in a repository cloned beside it): once the
//! folder is located, reading it is the same. It never shells out; keeping a
//! sibling clone current is the composition root's business.
//!
//! A page is a file named `<id>-<slug>.md`, anywhere under the design folder: pages may
//! live in subfolders (`decisions/<id>-<slug>.md`). The walk reads only `*.md` files and
//! skips `target`, `.git`, `node_modules` and hidden folders. The index is a Markdown file
//! with one `- <id> <status> — <title>` line per page; other lines, headings such as
//! `## decisions/` included, are ignored.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crate::domain::{PageId, PageStatus};
use crate::ports::{Design, Page, PortError};

mod papers;
pub use papers::{PapersDesign, WithPapers};

/// The index file's name when the manifest names none.
pub const DEFAULT_INDEX_FILE: &str = crate::manifest::DEFAULT_DESIGN_INDEX;

/// The page files' extension.
const PAGE_EXTENSION: &str = "md";

/// Folders the page walk never enters, besides hidden ones.
const SKIPPED_DIRS: [&str; 3] = ["target", ".git", "node_modules"];

/// Where a page id ends and its slug begins in a file name.
const ID_SEPARATOR: char = '-';

/// What the index says about one page.
struct IndexEntry {
    id: String,
    status: String,
    title: String,
}

impl IndexEntry {
    /// Reads `- <id> <status> — <title>`; any other line is not an entry.
    fn parse(line: &str) -> Option<Self> {
        let entry = line.trim().strip_prefix("- ")?;
        let (id, rest) = entry.trim_start().split_once(char::is_whitespace)?;
        let (status, title) = rest.trim_start().split_once(char::is_whitespace)?;
        let title = title.trim_start().strip_prefix('—')?.trim();
        (!id.is_empty() && !status.is_empty()).then(|| Self {
            id: id.to_owned(),
            status: status.to_owned(),
            title: title.to_owned(),
        })
    }
}

/// A page that matched a search, with the lines that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    /// The page.
    pub id: PageId,
    /// The matching lines, in page order, trimmed.
    pub lines: Vec<String>,
}

/// A design source that is a directory of pages and an index file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirDesign {
    dir: PathBuf,
    /// The index file as a path of its own, not relative to `dir`.
    index: PathBuf,
}

impl DirDesign {
    /// A source over `dir`, with the index at [`DEFAULT_INDEX_FILE`] inside it.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let index = dir.join(DEFAULT_INDEX_FILE);
        Self { dir, index }
    }

    /// A source over `dir` with its index at `index`, the two paths the manifest gives
    /// (`DesignSection::dir` and `DesignSection::index_path`).
    pub fn at(dir: impl Into<PathBuf>, index: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            index: index.into(),
        }
    }

    /// Names the index file, relative to the pages' directory.
    #[must_use]
    pub fn with_index(mut self, index: impl AsRef<Path>) -> Self {
        self.index = self.dir.join(index);
        self
    }

    /// Every page whose text holds the query, ignoring case, with its matching lines.
    ///
    /// [`Design::search`] is this without the lines.
    pub fn search_lines(&self, query: &str) -> Result<Vec<SearchHit>, PortError> {
        if query.trim().is_empty() {
            return Err(PortError::Rejected("an empty search query".to_owned()));
        }
        let needle = query.to_lowercase();
        let mut hits = Vec::new();
        for (id, path) in self.page_files()? {
            let text = self.read(&path)?;
            let lines: Vec<String> = text
                .lines()
                .filter(|line| line.to_lowercase().contains(&needle))
                .map(|line| line.trim().to_owned())
                .collect();
            if !lines.is_empty() {
                hits.push(SearchHit { id, lines });
            }
        }
        Ok(hits)
    }

    /// The page files by id, in id order; the index file is not a page.
    ///
    /// Walks the design folder and its subfolders. When two files claim one id, the one
    /// whose path sorts first wins, so the answer does not depend on the disk's order.
    fn page_files(&self) -> Result<BTreeMap<PageId, PathBuf>, PortError> {
        let index_path = &self.index;
        let mut files = BTreeMap::new();
        let mut pending = vec![self.dir.clone()];
        while let Some(folder) = pending.pop() {
            let entries = fs::read_dir(&folder).map_err(|error| self.io_error(&folder, &error))?;
            for entry in entries {
                let entry = entry.map_err(|error| self.io_error(&folder, &error))?;
                let path = entry.path();
                let file_type = entry
                    .file_type()
                    .map_err(|error| self.io_error(&path, &error))?;
                if file_type.is_dir() {
                    if !is_skipped(&entry.file_name()) {
                        pending.push(path);
                    }
                    continue;
                }
                if path == *index_path || !is_page_file(&path) {
                    continue;
                }
                let id = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.split_once(ID_SEPARATOR))
                    .and_then(|(id, _slug)| PageId::from_str(id).ok());
                if let Some(id) = id {
                    match files.entry(id) {
                        Entry::Vacant(slot) => {
                            slot.insert(path);
                        }
                        Entry::Occupied(mut slot) if path < *slot.get() => {
                            slot.insert(path);
                        }
                        Entry::Occupied(_) => {}
                    }
                }
            }
        }
        Ok(files)
    }

    /// The index entry for a page, or `NotFound`.
    fn index_entry(&self, id: &PageId) -> Result<IndexEntry, PortError> {
        let text = self.read(&self.index)?;
        text.lines()
            .filter_map(IndexEntry::parse)
            .find(|entry| entry.id == id.as_ref())
            .ok_or_else(|| PortError::NotFound(format!("page {id} in the index")))
    }

    fn read(&self, path: &Path) -> Result<String, PortError> {
        fs::read_to_string(path).map_err(|error| self.io_error(path, &error))
    }

    /// A missing file or folder is the source being absent; anything else is a failed backend.
    fn io_error(&self, path: &Path, error: &io::Error) -> PortError {
        let message = format!("design source {}: {error}", path.display());
        if error.kind() == io::ErrorKind::NotFound {
            PortError::Unavailable(message)
        } else {
            PortError::Backend(message)
        }
    }
}

/// Whether the walk leaves this folder alone: a hidden folder or one of [`SKIPPED_DIRS`].
fn is_skipped(name: &OsStr) -> bool {
    let name = name.to_string_lossy();
    name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref())
}

/// Whether the path is a Markdown file the page lookup may read.
fn is_page_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == PAGE_EXTENSION) && path.is_file()
}

fn parse_status(id: &PageId, status: &str) -> Result<PageStatus, PortError> {
    PageStatus::from_str(status)
        .map_err(|_| PortError::Backend(format!("page {id} has unknown status `{status}`")))
}

impl Design for DirDesign {
    fn page(&self, id: &PageId) -> Result<Page, PortError> {
        let files = self.page_files()?;
        let path = files
            .get(id)
            .ok_or_else(|| PortError::NotFound(format!("page {id}")))?;
        let entry = self.index_entry(id)?;
        Ok(Page {
            id: id.clone(),
            title: entry.title,
            status: parse_status(id, &entry.status)?,
            text: self.read(path)?,
        })
    }

    fn search(&self, query: &str) -> Result<Vec<PageId>, PortError> {
        let hits = self.search_lines(query)?;
        Ok(hits.into_iter().map(|hit| hit.id).collect())
    }

    fn status(&self, id: &PageId) -> Result<PageStatus, PortError> {
        let entry = self.index_entry(id)?;
        parse_status(id, &entry.status)
    }

    /// Every entry of the index file, in id order. An id that is not a page id is skipped;
    /// when the index lists one id twice, the first line wins, as for [`Design::page`].
    fn index(&self) -> Result<Vec<(PageId, PageStatus, String)>, PortError> {
        let text = self.read(&self.index)?;
        let mut entries = BTreeMap::new();
        for entry in text.lines().filter_map(IndexEntry::parse) {
            let Ok(id) = PageId::from_str(&entry.id) else {
                continue;
            };
            if let Entry::Vacant(slot) = entries.entry(id.clone()) {
                let status = parse_status(&id, &entry.status)?;
                slot.insert((status, entry.title));
            }
        }
        Ok(entries
            .into_iter()
            .map(|(id, (status, title))| (id, status, title))
            .collect())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod index_tests {
    use super::*;

    #[test]
    fn the_index_lists_id_status_and_title_in_id_order() {
        let dir = tempfile::tempdir().expect("temp dir");
        let index = "# Index\n\n## decisions/\n\
            - 1002 proposed — Retry window\n\
            - 1001 decided — Export of the reading list\n\
            - 1001 current — A second line for 1001\n\
            not an entry\n";
        fs::write(dir.path().join(DEFAULT_INDEX_FILE), index).expect("index");

        let entries = DirDesign::new(dir.path()).index().expect("index");

        let shown: Vec<String> = entries
            .iter()
            .map(|(id, status, title)| format!("{id} {status} {title}"))
            .collect();
        assert_eq!(
            shown,
            [
                "1001 decided Export of the reading list",
                "1002 proposed Retry window"
            ]
        );
    }

    #[test]
    fn a_missing_index_file_is_unavailable() {
        let dir = tempfile::tempdir().expect("temp dir");

        let error = DirDesign::new(dir.path()).index().expect_err("no index");

        assert!(matches!(error, PortError::Unavailable(_)), "{error:?}");
    }
}
