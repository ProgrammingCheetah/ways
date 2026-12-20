//! A project's releases: their folders, `release.toml`, and finding one by any of its names
//! (0.6.6 design, D3, D4, D8).

mod file;
mod give;
mod list;
mod new;
mod rename;
mod resolve;
mod suggested_label;
mod to_label;

pub use file::{ReleaseFile, read_release_file, write_release_file};
pub use give::{GiveError, give_number};
pub use list::Releases;
pub use new::{NewRelease, new_release};
pub use rename::{RenameError, rename};
pub use resolve::{ResolveError, release_key, releases_of};

/// How a sentence names the way to make a release (D37, D38).
pub const NEW_RELEASE: &str = "New Release (`N` in the chair, or `zaf release new`)";
pub use suggested_label::{Suggested, apply_suggested_label, suggested_label};
pub use to_label::{ToLabel, ToLabelError, check_to_label, to_label};
