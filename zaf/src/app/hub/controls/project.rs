//! What the controls that run for a project share: the listed project a body names, and the
//! version it is run for, given or remembered on its entry (`POST /api/tick`, `POST /api/watch`).
//! That version is a release's number (0.6.6 design, D31): the name is resolved here.

use std::io;
use std::path::Path;

use super::tick::valid_version;
use crate::app::projects::{ProjectEntry, Projects};
use crate::app::releases::{Releases, ResolveError};
use crate::composition::Composition;
use crate::domain::ReleaseVersion;

/// The release a run is for: the number the run takes and the key its papers take (D25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Numbered {
    pub number: String,
    pub key: ReleaseVersion,
}

/// A request refused before anything ran: the status and why, in plain words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Refusal {
    pub status: &'static str,
    pub why: String,
}

impl Refusal {
    pub(super) fn new(status: &'static str, why: impl Into<String>) -> Self {
        Self {
            status,
            why: why.into(),
        }
    }
}

/// The entry of the project whose root is `project`, or the refusal: a project not on the list is
/// never reached.
pub(super) fn listed(home: &Path, project: &Path) -> Result<ProjectEntry, Refusal> {
    let wanted = std::fs::canonicalize(project).unwrap_or_else(|_: io::Error| project.to_owned());
    Projects::read(home)
        .into_iter()
        .find(|entry| entry.folder == wanted || entry.folder == project)
        .ok_or_else(|| {
            Refusal::new(
                "404 Not Found",
                format!(
                    "{} is not on this machine's project list",
                    project.display()
                ),
            )
        })
}

/// The release a run for `entry` builds: the one `given`, which replaces the remembered one, else
/// the remembered one; refused when there is neither, or when it names no numbered release. A
/// number that is not the remembered one is remembered before the run, and one that cannot be
/// remembered is why nothing runs.
pub(super) fn version_for(
    home: &Path,
    entry: &ProjectEntry,
    given: Option<String>,
) -> Result<Numbered, Refusal> {
    let root = entry.folder.display();
    let name = match (given, &entry.version) {
        (Some(given), _) => {
            if !valid_version(&given) {
                return Err(Refusal::new(
                    "400 Bad Request",
                    format!(
                        "{given:?} is not a version: use letters, digits, dots and hyphens, \
                         such as 0.4.0"
                    ),
                ));
            }
            given
        }
        (None, Some(remembered)) => remembered.clone(),
        (None, None) => {
            return Err(Refusal::new(
                "400 Bad Request",
                format!(
                    "a version is needed: none is remembered for {root}; send version once, \
                     the milestone its instances build"
                ),
            ));
        }
    };
    let release = numbered(home, &entry.folder, &name)?;
    if entry.version.as_deref() != Some(release.number.as_str())
        && let Err(error) = Projects::remember_version(home, &entry.folder, &release.number)
    {
        return Err(Refusal::new(
            "500 Internal Server Error",
            format!("the version could not be remembered, so nothing ran: {error}"),
        ));
    }
    Ok(release)
}

/// The numbered release `name` names in the project at `root` (D8), or the refusal.
fn numbered(home: &Path, root: &Path, name: &str) -> Result<Numbered, Refusal> {
    let refused = |why: String| Refusal::new("409 Conflict", why);
    let unreadable = |why: String| refused(format!("the releases cannot be read: {why}"));
    let composition = Composition::load_with_home(root, Some(home))
        .map_err(|error| unreadable(error.to_string()))?;
    let vcs = composition.vcs().ok();
    let releases = Releases::read(
        root,
        composition.manifest(),
        &composition.state_dir(),
        vcs.as_deref(),
        None,
    );
    let release = releases.resolve(name).map_err(|error| match error {
        ResolveError::NoSuchRelease(name) => refused(format!("no release is called {name}")),
        ResolveError::Unreadable(why) => unreadable(why),
    })?;
    match &release.number {
        Some(number) => Ok(Numbered {
            number: number.as_str().to_owned(),
            key: release.key.clone(),
        }),
        None => Err(refused(format!(
            "{} has no number yet: give it one in Waiting on You",
            release.shown()
        ))),
    }
}
