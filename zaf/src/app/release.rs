//! The release folder of a version: where its objectives and design documents live.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use semver::Version;

use super::epic::EpicLine;
use crate::domain::plan::vocabulary::{self, VocabularyError};
use crate::domain::plan::{Name, Vocabulary};
use crate::domain::screen::{Line, Meaning, Text};
use crate::domain::{
    ArchivedBy, DocumentSignature, Epic, EpicStage, ReleaseVersion, SignatureState, VersionState,
    of_version, signed_once,
};
use crate::manifest::Manifest;
use crate::ports::{Board, BranchName, Forge, PortError, Vcs};

pub mod released;

/// The placeholder `[release] folder` holds for the version.
const VERSION_PLACEHOLDER: &str = "{version}";

/// The document that records what the Engineer and the model understood of a release.
const UNDERSTANDING_FILE: &str = "understanding.md";

/// The document that states a release's objectives.
const OBJECTIVES_FILE: &str = "objectives.md";

/// What an older release folder holds in place of the objectives document.
const SCOPE_FILE: &str = "scope.md";

/// The release's design document.
const DESIGN_FILE: &str = "design.md";

/// The file the old way of signing kept in a release folder.
const SIGNOFF_FILE: &str = "signoff.md";

/// The folder holding one version's release documents, resolved from `[release] folder`.
///
/// Read by [`phase_due`], and through it by `zaf begin` and `zaf status`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseFolder {
    path: PathBuf,
}

impl ReleaseFolder {
    /// `ReleaseFolder::of(root, manifest, version)`: resolves the folder of `version` under the
    /// project `root`, from the manifest's `[release] folder` with `{version}` replaced. Nothing
    /// is read or made.
    pub fn of(root: &Path, manifest: &Manifest, version: &str) -> Self {
        let pattern = manifest.release.folder.to_string_lossy();
        let relative = pattern.replace(VERSION_PLACEHOLDER, version);
        Self {
            path: root.join(relative),
        }
    }

    /// The folder's absolute path (under `root`), whether or not it exists yet.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Makes the folder, with its parents, when it is missing; an existing one is left as it is.
    pub fn ensure(&self) -> io::Result<()> {
        std::fs::create_dir_all(&self.path)
    }

    /// `objectives_document() -> Option<PathBuf>`: the objectives document the folder holds,
    /// `objectives.md` when present, else `scope.md`, else none.
    pub fn objectives_document(&self) -> Option<PathBuf> {
        [OBJECTIVES_FILE, SCOPE_FILE]
            .into_iter()
            .map(|name| self.path.join(name))
            .find(|path| path.is_file())
    }

    /// Whether the folder holds `signoff.md`: it was made the old way, and zaf leaves it alone.
    pub fn has_signoff(&self) -> bool {
        self.path.join(SIGNOFF_FILE).is_file()
    }

    /// `design_document() -> PathBuf`: where the release's `design.md` is, whether or not it
    /// exists.
    pub fn design_document(&self) -> PathBuf {
        self.path.join(DESIGN_FILE)
    }

    /// `understanding_document() -> PathBuf`: where the release's `understanding.md` is,
    /// whether or not it exists.
    pub fn understanding_document(&self) -> PathBuf {
        self.path.join(UNDERSTANDING_FILE)
    }
}

/// The phase a version is due for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Phase {
    /// The understanding document is due, before the objectives.
    Understanding,
    /// The objectives document is missing, unsigned, or edited since it was signed.
    Objectives,
    /// The objectives are signed; the design is unsigned.
    Design,
    /// Both documents are signed.
    Nothing,
}

impl Phase {
    /// The phase's name, as `zaf status` prints it and its JSON carries it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Understanding => "understanding",
            Self::Objectives => "objectives",
            Self::Design => "design",
            Self::Nothing => "nothing",
        }
    }

    /// The words for the phase when it is due, as `zaf begin` and the chair say it to the
    /// Engineer (0.6.5 D22).
    pub fn words(self) -> &'static str {
        match self {
            Self::Objectives => "objectives interview",
            Self::Understanding | Self::Design | Self::Nothing => self.name(),
        }
    }
}

/// A signature block that does not read, for the caller to print.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MalformedBlock {
    /// The document it is in.
    pub path: PathBuf,
    /// The 1-based line at fault.
    pub line: usize,
    /// What is wrong there.
    pub reason: String,
}

/// The phase due for a version, with the malformed block that held its document back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhaseDue {
    /// The phase due.
    pub phase: Phase,
    /// The malformed block of the document the phase is due for; empty when it is not malformed.
    pub malformed: Vec<MalformedBlock>,
}

/// How a document stands: signed, not signed (missing, or edited since), or malformed.
enum Standing {
    Signed,
    Unsigned,
    Malformed(MalformedBlock),
}

fn standing(path: &Path) -> Standing {
    // A document that cannot be read counts as not signed.
    let Ok(text) = std::fs::read_to_string(path) else {
        return Standing::Unsigned;
    };
    match DocumentSignature::read(&text) {
        SignatureState::Signed { .. } => Standing::Signed,
        SignatureState::Unsigned => Standing::Unsigned,
        SignatureState::Malformed { line, reason } => Standing::Malformed(MalformedBlock {
            path: path.to_path_buf(),
            line,
            reason,
        }),
    }
}

/// `git hash-object` of `bytes`: the SHA-1 of `blob <len>\0` then the bytes, in lowercase hex.
///
/// Computed with the `sha1` crate (the RustCrypto one, beside `sha2`), so no `git` process runs.
fn git_blob_hash(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(format!("blob {}\0", bytes.len()));
    hasher.update(bytes);
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The text of a table cell inside one pair of backticks; none for any other cell.
fn backticked(cell: &str) -> Option<&str> {
    cell.trim().strip_prefix('`')?.strip_suffix('`')
}

/// Whether a `signoff.md` holds a row signing `name` with `hash`: a Markdown table row whose
/// first cell is the file name and whose second is its 40-hex hash, each in backticks. Later
/// cells and header rows are ignored.
fn signoff_row_signs(signoff: &str, name: &str, hash: &str) -> bool {
    signoff.lines().any(|line| {
        let mut cells = line.trim().strip_prefix('|').unwrap_or("").split('|');
        let (Some(file), Some(value)) = (cells.next(), cells.next()) else {
            return false;
        };
        backticked(file) == Some(name)
            && backticked(value).is_some_and(|value| value.eq_ignore_ascii_case(hash))
    })
}

/// `document_signed(folder, document)`: whether the release document `document` (a file of
/// `folder`, such as its design) reads as signed.
///
/// It is signed when zaf's signature block holds ([`DocumentSignature`]), or when a row of the
/// folder's `signoff.md` names the file and holds its `git hash-object` value as it reads now. A
/// row for another file, or a stale hash, does not sign; neither does a missing or unreadable
/// document. Read by the vocabulary load, which refuses a plan on an unsigned design.
pub fn document_signed(folder: &ReleaseFolder, document: &Path) -> bool {
    if matches!(standing(document), Standing::Signed) {
        return true;
    }
    let (Some(name), Ok(bytes), Ok(signoff)) = (
        document.file_name().and_then(|name| name.to_str()),
        std::fs::read(document),
        std::fs::read_to_string(folder.path().join(SIGNOFF_FILE)),
    ) else {
        return false;
    };
    signoff_row_signs(&signoff, name, &git_blob_hash(&bytes))
}

/// `signed_at(path) -> Option<SystemTime>`: when the document at `path` was signed, read from
/// its signature block; none for a missing, unreadable or unsigned document. The chain (D14)
/// compares these times. A block whose hash no longer matches the body (an edit since) or a
/// malformed block reads as none, as [`document_signed`] reads them as not signed.
pub fn signed_at(path: &Path) -> Option<SystemTime> {
    let text = std::fs::read_to_string(path).ok()?;
    match DocumentSignature::read(&text) {
        SignatureState::Signed { at, .. } => Some(at),
        SignatureState::Unsigned | SignatureState::Malformed { .. } => None,
    }
}

/// `stale(folder, phase)`: whether the signed document of `phase` was signed before the one it
/// rests on (D14). Only in a folder whose `understanding.md` is signed: objectives signed before
/// the Understanding, else a design signed before the objectives. Equal times are not stale. Read
/// once here by [`phase_due`], and by `complete_phase`, which asks about such a document.
pub fn stale(folder: &ReleaseFolder, phase: Phase) -> bool {
    let Some(understanding) = signed_at(&folder.understanding_document()) else {
        return false;
    };
    let objectives = folder
        .objectives_document()
        .and_then(|path| signed_at(&path));
    match phase {
        Phase::Objectives => objectives.is_some_and(|at| at < understanding),
        Phase::Design => {
            let design = signed_at(&folder.design_document());
            !stale(folder, Phase::Objectives)
                && design
                    .zip(objectives)
                    .is_some_and(|(design, on)| design < on)
        }
        Phase::Understanding | Phase::Nothing => false,
    }
}

impl PhaseDue {
    fn of(phase: Phase, standing: Standing) -> Self {
        let malformed = match standing {
            Standing::Malformed(block) => vec![block],
            Standing::Signed | Standing::Unsigned => Vec::new(),
        };
        Self { phase, malformed }
    }
}

/// Whether the folder is an older one (no `understanding.md`) whose objectives were signed once,
/// so an edit or a broken block there makes the objectives due again (D18).
fn older_folder_signed_once(folder: &ReleaseFolder) -> bool {
    !folder.understanding_document().exists()
        && folder
            .objectives_document()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .is_some_and(|text| signed_once(&text))
}

/// `phase_due(folder, epics, version)`: the phase due for `version`, worked out from the folder
/// and the board's open `epics` each time and stored nowhere.
///
/// Understanding comes first (the design's D3): while neither the objectives document nor
/// `understanding.md` is signed, Understanding is due. Once the Understanding is signed,
/// objectives are due while the objectives document is missing or not signed (an edit below its
/// block unsigns it). A folder whose objectives (or `scope.md`) are signed never has
/// Understanding due, so an older folder with no `understanding.md` reads as it always did.
/// Design is due once the objectives are signed, while `design.md` is not signed.
/// A signed document older than the one it rests on is due again ([`stale`], D14).
/// Nothing is due after that, whether or not an epic of `version` is open: signing the design
/// takes an open epic of the version, so a signed design with none means every epic of it is
/// closed and the version is built ([`stage`]). A malformed block counts as not signed and comes
/// back with its path and line.
pub fn phase_due(folder: &ReleaseFolder, _epics: &[Epic], _version: &str) -> PhaseDue {
    let objectives = folder
        .objectives_document()
        .map_or(Standing::Unsigned, |path| standing(&path));
    if !matches!(objectives, Standing::Signed) || stale(folder, Phase::Objectives) {
        let understanding = standing(&folder.understanding_document());
        if matches!(understanding, Standing::Signed) {
            return PhaseDue::of(Phase::Objectives, objectives);
        }
        if older_folder_signed_once(folder) {
            return PhaseDue::of(Phase::Objectives, objectives);
        }
        return PhaseDue::of(Phase::Understanding, understanding);
    }
    let design = standing(&folder.design_document());
    if !matches!(design, Standing::Signed) || stale(folder, Phase::Design) {
        return PhaseDue::of(Phase::Design, design);
    }
    PhaseDue::of(Phase::Nothing, Standing::Signed)
}

/// An open epic of the version, as `zaf begin` prints it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct EpicToSign {
    /// The epic's line: its id, stage and tally.
    #[serde(flatten)]
    pub epic: EpicLine,
    /// Whether it still wants the Engineer's signature (not signed, or edited since).
    pub unsigned: bool,
}

impl EpicToSign {
    /// The lines printed: the epic's line, then for an epic not signed `  zaf epic sign <id>`.
    pub fn render(&self) -> String {
        if self.unsigned {
            format!(
                "{}\n  zaf epic sign {}",
                self.epic.render(),
                self.epic.number
            )
        } else {
            self.epic.render()
        }
    }
}

/// Where a version stands, worked out on each read and stored nowhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stage {
    /// The objectives are missing, unsigned, or edited since they were signed.
    Objectives,
    /// The objectives are signed; the design is not.
    Design,
    /// Both documents are signed and an open epic of the version is unsigned: every open epic of
    /// the version, each marked as signed or not.
    Epics(Vec<EpicToSign>),
    /// Every open epic of the version is signed and one is not done.
    Build,
    /// Every open epic of the version is done, or none is open.
    Built,
}

/// `stage(root, manifest, board, version)`: the stage `version` stands at, read from its release
/// folder and the board's open epics.
///
/// Objectives and design are as [`phase_due`] says. Past them it is [`Stage::Epics`] while an
/// open epic of the version is unsigned, [`Stage::Build`] once every one is signed and one is not
/// done, and [`Stage::Built`] once every one is done or none is open.
pub fn stage(
    root: &Path,
    manifest: &Manifest,
    board: &dyn Board,
    version: &str,
) -> Result<Stage, PortError> {
    let folder = ReleaseFolder::of(root, manifest, version);
    let epics = board.epics()?;
    Ok(match phase_due(&folder, &epics, version).phase {
        Phase::Understanding | Phase::Objectives => Stage::Objectives,
        Phase::Design => Stage::Design,
        Phase::Nothing => stage_of_epics(&epics, version),
    })
}

fn stage_of_epics(epics: &[Epic], version: &str) -> Stage {
    let open: Vec<&Epic> = of_version(epics, version).collect();
    if open.iter().any(|epic| !epic.signed()) {
        let lines = open
            .into_iter()
            .map(|epic| EpicToSign {
                epic: EpicLine::from(epic),
                unsigned: !epic.signed(),
            })
            .collect();
        Stage::Epics(lines)
    } else if open.iter().all(|epic| epic.stage() == EpicStage::Done) {
        Stage::Built
    } else {
        Stage::Build
    }
}

/// `release_versions(root, manifest)`: the versions of the release folders under `root`, the
/// `{version}` segment of `[release] folder` read as the version, oldest first. A name that does
/// not start with a digit is no version, and a folder that does not hold the pattern's rest is
/// no release folder.
pub fn release_versions(root: &Path, manifest: &Manifest) -> Vec<String> {
    let pattern = &manifest.release.folder;
    let components: Vec<_> = pattern.components().collect();
    let Some(at) = components.iter().position(|part| {
        part.as_os_str()
            .to_string_lossy()
            .contains(VERSION_PLACEHOLDER)
    }) else {
        return Vec::new();
    };
    let parent: PathBuf = components[..at].iter().collect();
    let segment = components[at].as_os_str().to_string_lossy();
    let (prefix, suffix) = segment
        .split_once(VERSION_PLACEHOLDER)
        .unwrap_or((&segment, ""));
    let Ok(entries) = std::fs::read_dir(root.join(parent)) else {
        return Vec::new();
    };
    let mut versions: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter_map(|name| {
            let version = name.strip_prefix(prefix)?.strip_suffix(suffix)?;
            version
                .starts_with(|c: char| c.is_ascii_digit())
                .then(|| version.to_owned())
        })
        .filter(|version| ReleaseFolder::of(root, manifest, version).path().is_dir())
        .collect();
    versions.sort_by_cached_key(|version| version_key(version));
    versions
}

/// The name of the versions file, which sits beside the release folders (0.6.5 design I1).
const VERSIONS_FILE: &str = "versions.toml";

/// `versions_file(root, manifest)`: where the versions file is: in the folder that holds the
/// release folders, the part of `[release] folder` before its `{version}` segment. Nothing is
/// read. [`release_versions`] never takes it for a release folder: it is a file, and its name
/// starts with no digit.
pub fn versions_file(root: &Path, manifest: &Manifest) -> PathBuf {
    let parent: PathBuf = manifest
        .release
        .folder
        .components()
        .take_while(|part| {
            !part
                .as_os_str()
                .to_string_lossy()
                .contains(VERSION_PLACEHOLDER)
        })
        .collect();
    root.join(parent).join(VERSIONS_FILE)
}

/// `read_versions_file(path)`: the entries of the versions file at `path`, each version with the
/// state its table gives. A missing file reads as no entry.
///
/// A table holds `state = "archived"` and `at`, a TOML offset date-time (#2839), or
/// `state = "active"`. A state word this zaf does not know reads as [`VersionState::Unknown`] for
/// that version, saying to update zaf. A file that cannot be read, is not TOML, holds an entry
/// that is not a table, or an archived entry whose `at` is missing or not an offset date-time, is
/// refused whole, with the reason: nothing starts, and the file is never written.
pub fn read_versions_file(path: &Path) -> Result<Vec<(String, VersionState)>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{} cannot be read: {error}", path.display())),
    };
    let table: toml::Table = text
        .parse()
        .map_err(|error| format!("{} does not parse: {error}", path.display()))?;
    table
        .iter()
        .map(|(version, entry)| {
            let bad = |why: &str| format!("{} does not parse: [{version}] {why}", path.display());
            let entry = entry.as_table().ok_or_else(|| bad("is not a table"))?;
            let state = entry
                .get("state")
                .and_then(toml::Value::as_str)
                .ok_or_else(|| bad("has no `state` word"))?;
            let state = match state {
                "active" => VersionState::Active,
                "archived" => {
                    let at = match entry.get("at") {
                        Some(toml::Value::Datetime(at)) => system_time_of(at),
                        _ => None,
                    };
                    let at = at.ok_or_else(|| bad("has no `at` that is an offset date-time"))?;
                    VersionState::Archived(ArchivedBy::Engineer { at })
                }
                other => VersionState::Unknown(format!(
                    "the state \"{other}\" of {version} in {} is not one this zaf knows: update zaf",
                    path.display()
                )),
            };
            Ok((version.clone(), state))
        })
        .collect()
}

/// The instant of a TOML offset date-time; none for a date, a time or a local date-time.
fn system_time_of(at: &toml::value::Datetime) -> Option<SystemTime> {
    let (date, time, offset) = (at.date?, at.time?, at.offset?);
    let (year, month, day) = (
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
    );
    // Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let minutes = match offset {
        toml::value::Offset::Z => 0,
        toml::value::Offset::Custom { minutes } => i64::from(minutes),
    };
    let seconds = days * 86_400
        + i64::from(time.hour) * 3_600
        + i64::from(time.minute) * 60
        + i64::from(time.second.unwrap_or(0))
        - minutes * 60;
    let nanos = std::time::Duration::from_nanos(u64::from(time.nanosecond.unwrap_or(0)));
    let base = if seconds >= 0 {
        SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds.unsigned_abs())
    } else {
        SystemTime::UNIX_EPOCH - std::time::Duration::from_secs(seconds.unsigned_abs())
    };
    Some(base + nanos)
}

/// A version's numeric parts, so `0.9.0` sorts before `0.10.0`; the text breaks a tie.
fn version_key(version: &str) -> (Vec<u64>, String) {
    let numbers = version
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .collect();
    (numbers, version.to_owned())
}

/// `version_state(released, archived_at)`: the state of a version from its two answers. A released
/// version is archived by its release; else an entry in the versions file (`archived_at`, when the
/// Engineer archived it) archives it by the Engineer; neither means active. No I/O.
pub fn version_state(released: bool, archived_at: Option<SystemTime>) -> VersionState {
    match (released, archived_at) {
        (true, _) => VersionState::Archived(ArchivedBy::Release),
        (false, Some(at)) => VersionState::Archived(ArchivedBy::Engineer { at }),
        (false, None) => VersionState::Active,
    }
}

/// `is_released(root, manifest, vcs, version)`: whether the version is released, which is when
/// the version control holds the tag `[release] tag` names for it. With no such key, or a
/// version control that cannot say, no version counts as released.
pub fn is_released(root: &Path, manifest: &Manifest, vcs: Option<&dyn Vcs>, version: &str) -> bool {
    let (Some(pattern), Some(vcs)) = (&manifest.release.tag, vcs) else {
        return false;
    };
    let tag = pattern.replace(VERSION_PLACEHOLDER, version);
    vcs.has_tag(root, &tag).unwrap_or(false)
}

/// `is_released_by(state_dir, root, manifest, vcs, forge, version)`: whether the version is
/// released. With `[release] tag` named, the tag alone answers ([`is_released`]). Without it, the
/// version is released when its integration branch (`[branches] integration`) has a merged pull
/// request into the forge's default branch; one closed unmerged is no release. A merge once seen
/// is kept in `state_dir` ([`released::keep`]) and the forge is not asked again. A forge that
/// cannot say, or no forge, reads as not released.
pub fn is_released_by(
    state_dir: &Path,
    root: &Path,
    manifest: &Manifest,
    vcs: Option<&dyn Vcs>,
    forge: Option<&dyn Forge>,
    version: &str,
) -> bool {
    if manifest.release.tag.is_some() {
        return is_released(root, manifest, vcs, version);
    }
    let release = ReleaseVersion::from(version);
    if released::seen(state_dir, &release) {
        return true;
    }
    let Some(forge) = forge else {
        return false;
    };
    let pattern: &str = manifest.branches.integration.as_ref();
    let head = pattern.replace(VERSION_PLACEHOLDER, version);
    let Ok(base) = forge.default_branch() else {
        return false;
    };
    match forge.merged_from(&BranchName::from(head), &base) {
        Ok(Some(_)) => {
            // Not keeping it only costs another question next time.
            let _ = released::keep(state_dir, &release);
            true
        }
        _ => false,
    }
}

/// Why a version was not selected ([`select_version`]). Each message is one line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SelectRefusal {
    /// The text is no version a release folder may be named for.
    #[error("{0:?} is not a version: give all three numbers, such as 0.7.0")]
    NotAVersion(String),
    /// The manifest's `[release] folder` names no `{version}`, so no folder is a version's.
    #[error("the manifest's `[release] folder` holds no `{{version}}`: no release can be selected")]
    NoPattern,
    /// The version is already released.
    #[error("{0} is already released: nothing was selected")]
    Released(String),
    /// The version already has its release folder.
    #[error("{0} is already begun ({1}): nothing was selected")]
    Begun(String, String),
    /// The folder could not be made.
    #[error("the release folder of {0} could not be made: {1}")]
    Io(String, String),
}

/// The longest version [`select_version`] takes.
const MAX_SELECTED: usize = 64;

/// `select_version(root, manifest, vcs, version)`: makes `version` the release that is due next,
/// by making its release folder, and hands back the folder. Nothing else is stored: a folder with
/// no objectives is a release whose objectives are due ([`due_releases`]), so the version waits on
/// the Engineer from the next read on.
///
/// Refused, with nothing made, for a text that is no full version (major, minor and patch, as
/// the build's steps need it), a version already released ([`is_released`]) and one whose folder
/// is already there.
pub fn select_version(
    root: &Path,
    manifest: &Manifest,
    vcs: Option<&dyn Vcs>,
    version: &str,
) -> Result<PathBuf, SelectRefusal> {
    // A full version, as the build's own steps read it (`open_release`, the watch view): `0.7`
    // would be selected here and refused there.
    let named = version.len() <= MAX_SELECTED && Version::parse(version).is_ok();
    if !named {
        return Err(SelectRefusal::NotAVersion(version.to_owned()));
    }
    if !manifest
        .release
        .folder
        .to_string_lossy()
        .contains(VERSION_PLACEHOLDER)
    {
        return Err(SelectRefusal::NoPattern);
    }
    if is_released(root, manifest, vcs, version) {
        return Err(SelectRefusal::Released(version.to_owned()));
    }
    let folder = ReleaseFolder::of(root, manifest, version);
    let shown = folder
        .path()
        .strip_prefix(root)
        .unwrap_or(folder.path())
        .display()
        .to_string();
    if folder.path().exists() {
        return Err(SelectRefusal::Begun(version.to_owned(), shown));
    }
    folder
        .ensure()
        .map_err(|error: io::Error| SelectRefusal::Io(version.to_owned(), error.to_string()))?;
    Ok(folder.path().to_owned())
}

/// `next_version(root, manifest, vcs)`: the minor after the highest version among the release
/// tags and the release folders, with patch 0 (0.5.2 gives 0.6.0), or 0.1.0 with neither.
///
/// The tags are those of `vcs` that match `[release] tag`, the `{version}` segment read as the
/// version; with no such key, or no `vcs`, or one that cannot list its tags, only the folders
/// count. A name that does not parse as a version is skipped. The one place setup, begin and the
/// build view ask for the next version.
pub fn next_version(root: &Path, manifest: &Manifest, vcs: Option<&dyn Vcs>) -> Version {
    let from_folders = release_versions(root, manifest);
    let from_tags = tag_versions(root, manifest, vcs);
    from_folders
        .iter()
        .chain(&from_tags)
        .filter_map(|text| Version::parse(text).ok())
        .max()
        .map_or(Version::new(0, 1, 0), |highest| {
            Version::new(highest.major, highest.minor + 1, 0)
        })
}

/// The version text of each tag of `vcs` that the `[release] tag` pattern matches.
pub(crate) fn tag_versions(root: &Path, manifest: &Manifest, vcs: Option<&dyn Vcs>) -> Vec<String> {
    let (Some(pattern), Some(vcs)) = (&manifest.release.tag, vcs) else {
        return Vec::new();
    };
    let (prefix, suffix) = pattern
        .split_once(VERSION_PLACEHOLDER)
        .unwrap_or((pattern, ""));
    let tags = vcs.tags(root).unwrap_or_default();
    tags.iter()
        .filter_map(|tag| tag.strip_prefix(prefix)?.strip_suffix(suffix))
        .map(str::to_owned)
        .collect()
}

/// A release whose objectives or design are due.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueRelease {
    /// The version.
    pub version: String,
    /// The phase due: objectives or design.
    pub phase: Phase,
    /// Each Deliverable the objectives or the design flags as unclear (D13), in document order.
    pub unclear: Vec<UnclearFlag>,
}

/// One `Unclear: DL<n>: <why>` line of a release's objectives or design (D13).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct UnclearFlag {
    /// The document that holds the flag: `objectives`, `scope` or `design`.
    pub document: String,
    /// The Deliverable's id: `DL<n>`.
    pub id: String,
    /// Why the document flags it.
    pub why: String,
}

impl UnclearFlag {
    /// The way on: reopen Understanding on the Deliverable (D12).
    pub fn way_on(&self, version: &str) -> String {
        format!(
            "Reopen Understanding on {id}: in zaf's chair, or `zaf begin --version {version} --phase understanding --deliverable {id}`.",
            id = self.id
        )
    }

    /// The flag as the screens say it: `release <v>: the <document> flags DL<n> as unclear`.
    pub fn headline(&self, version: &str) -> String {
        format!(
            "release {version}: the {} flags {} as unclear",
            self.document, self.id
        )
    }
}

/// Each flag the release's objectives (or scope) and design hold, read through the domain's
/// `unclear_lines`; a document that is not there holds none.
fn unclear_flags(folder: &ReleaseFolder) -> Vec<UnclearFlag> {
    let documents = [folder.objectives_document(), Some(folder.design_document())];
    documents
        .into_iter()
        .flatten()
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).ok()?;
            Some((name, text))
        })
        .flat_map(|(name, text)| {
            crate::domain::unclear_lines(&text)
                .into_iter()
                .map(move |(id, why)| UnclearFlag {
                    document: name.clone(),
                    id: id.to_string(),
                    why,
                })
        })
        .collect()
}

/// The way on from a due objectives or design phase (D9): those phases are the Engineer's
/// interviews, run in zaf's chair, so a terminal opens it with `zaf`. One text, read by `zaf
/// status`, `zaf epic list` and the MCP's refusal of `begin`.
pub const WAY_ON: &str = "Understanding, objectives and design are the Engineer's interviews: open zaf's chair in a terminal (`zaf`).";

impl DueRelease {
    /// The command that runs the phase.
    pub fn command(&self) -> String {
        format!("zaf begin --version {}", self.version)
    }

    /// The way on to the phase: [`WAY_ON`].
    pub fn way_on(&self) -> &'static str {
        WAY_ON
    }
}

/// `due_lines(version, phase)`: a due release as `zaf status` and `zaf epic list` print it, its
/// `release <v>: <phase> due` line and then the way-on line.
pub fn due_lines(version: &str, phase: &str) -> Vec<Line> {
    let piece = |meaning, text: &str| -> (Meaning, Text) { (meaning, Text::from(text)) };
    vec![
        vec![
            piece(Meaning::Waiting, "release "),
            piece(Meaning::Noun, version),
            piece(Meaning::Waiting, ": "),
            piece(Meaning::Waiting, phase),
            piece(Meaning::Waiting, " due"),
        ],
        vec![piece(Meaning::Verb, WAY_ON)],
    ]
}

/// `unclear_lines(version, flags)`: each flag as `zaf status` prints it, its
/// `release <v>: the <document> flags DL<n> as unclear` line and then the way on.
pub fn unclear_lines(version: &str, flags: &[UnclearFlag]) -> Vec<Line> {
    flags
        .iter()
        .flat_map(|flag| {
            [
                vec![(
                    Meaning::Waiting,
                    Text::from(flag.headline(version).as_str()),
                )],
                vec![(Meaning::Verb, Text::from(flag.way_on(version).as_str()))],
            ]
        })
        .collect()
}

/// `due_releases(root, manifest, epics, released)`: each release folder whose phase due is
/// objectives or design, oldest first.
///
/// A folder is left out when `released` says its version is already released, or when it holds a
/// `signoff.md`: those were made the old way, and zaf leaves them alone.
pub fn due_releases(
    root: &Path,
    manifest: &Manifest,
    epics: &[Epic],
    released: &dyn Fn(&str) -> bool,
) -> Vec<DueRelease> {
    release_versions(root, manifest)
        .into_iter()
        .filter(|version| !released(version))
        .filter_map(|version| {
            let folder = ReleaseFolder::of(root, manifest, &version);
            if folder.has_signoff() {
                return None;
            }
            let phase = phase_due(&folder, epics, &version).phase;
            let unclear = unclear_flags(&folder);
            (phase != Phase::Nothing).then_some(DueRelease {
                version,
                phase,
                unclear,
            })
        })
        .collect()
}

/// The line that opens the vocabulary block in a design (D5, I3).
const VOCABULARY_FENCE: &str = "```toml vocabulary";

/// The line that closes a fenced block.
const CLOSING_FENCE: &str = "```";

/// Why an epic's release vocabulary is not loaded. Each message is one line and ends with the way
/// on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VocabularyLoadError {
    /// The epic's body has no `Release: <version>` first line.
    #[error("epic #{epic} has no Release line: put `Release: <version>` first in its body")]
    NoRelease {
        /// The epic.
        epic: String,
    },
    /// The release's design is missing, not signed, or edited since it was signed.
    #[error(
        "the design of release {version} ({path}) is not signed: sign it, or sign it again after an edit, in zaf's chair (`zaf`)"
    )]
    Unsigned {
        /// The release.
        version: String,
        /// The design document.
        path: String,
    },
    /// The design holds more than one block; D5 allows the one.
    #[error(
        "the design of release {version} holds {count} vocabulary blocks: keep the one `toml vocabulary` block and sign the design again"
    )]
    ManyBlocks {
        /// The release.
        version: String,
        /// How many blocks.
        count: usize,
    },
    /// The block does not read; the parser's refusal is passed on.
    #[error(
        "the vocabulary block of release {version} does not read: {error}; fix the block and sign the design again"
    )]
    Block {
        /// The release.
        version: String,
        /// The parser's refusal.
        error: VocabularyError,
    },
    /// Names that are `existing` point at paths the head does not hold; every one is listed.
    #[error(
        "{}, not in the tree at {revision}: fix the paths in the design and sign it again, or drop `existing` from the names",
        missing_list(.missing)
    )]
    MissingPaths {
        /// Each name with its `existing` path, in the block's order.
        missing: Vec<(String, String)>,
        /// The head they were looked for at.
        revision: String,
    },
    /// The integration branch pattern names a ticket, so no one branch is the integration head.
    #[error("[branches] integration {0} names a ticket: it must name a release alone")]
    IntegrationPattern(String),
    /// The version control could not answer.
    #[error("the version control could not say what the integration head holds: {0}")]
    Vcs(String),
}

/// Each missing name with its path, joined by `;`.
fn missing_list(missing: &[(String, String)]) -> String {
    missing
        .iter()
        .map(|(name, path)| format!("name \"{name}\" is existing at `{path}`"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Whether the design [`release_vocabulary_of`] reads is signed already, or is about to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Design {
    /// A signed design: the plan's reading.
    Signed,
    /// A design the Engineer is about to sign: its text is read as it stands.
    ToSign,
}

/// `release_vocabulary(root, manifest, vcs, epic)`: the vocabulary of the signed design of the
/// release `epic`'s `Release:` line names (D5 to D7).
///
/// The folder is `[release] folder` for that version and the block is the one fenced
/// ```` ```toml vocabulary ```` in its `design.md`, read by [`vocabulary::parse`]. The design must be
/// signed ([`document_signed`]: zaf's block, or a matching `signoff.md` row). A design with no
/// block gives an empty vocabulary, so the plan declares its own names (D6). Each name that has
/// `existing` must have that path in the tree at the head of the integration branch
/// (`Vcs::path_at`), or the load is refused naming the name and the path (D7). Nothing is written.
///
/// Read by `plan check` and the outside-names check of the epic.
pub fn release_vocabulary(
    root: &Path,
    manifest: &Manifest,
    vcs: &dyn Vcs,
    epic: &Epic,
) -> Result<Vocabulary, VocabularyLoadError> {
    let version = epic
        .release()
        .ok_or_else(|| VocabularyLoadError::NoRelease {
            epic: epic.id.to_string(),
        })?;
    release_vocabulary_of(root, manifest, vcs, version, Design::Signed, None)
}

/// [`release_vocabulary`] for the release `version` itself: the one check the plan, the signing of
/// a design and `spawn start` all run (D17). `design` says whether the design is read signed or as
/// it stands to be signed. The `existing` paths are looked for at the integration branch; when
/// that branch is not cut yet and `fallback` names the default branch, there. Every missing path
/// is named in the one refusal.
pub fn release_vocabulary_of(
    root: &Path,
    manifest: &Manifest,
    vcs: &dyn Vcs,
    version: &str,
    design: Design,
    fallback: Option<&str>,
) -> Result<Vocabulary, VocabularyLoadError> {
    let folder = ReleaseFolder::of(root, manifest, version);
    let document = folder.design_document();
    let unsigned = || VocabularyLoadError::Unsigned {
        version: version.to_owned(),
        path: document.display().to_string(),
    };
    if design == Design::Signed && !document_signed(&folder, &document) {
        return Err(unsigned());
    }
    let text = std::fs::read_to_string(&document).map_err(|_| unsigned())?;
    let blocks = vocabulary_blocks(&text);
    let block = match blocks.as_slice() {
        [] => return Ok(Vocabulary::default()),
        [block] => block,
        many => {
            return Err(VocabularyLoadError::ManyBlocks {
                version: version.to_owned(),
                count: many.len(),
            });
        }
    };
    let parsed = vocabulary::parse(block).map_err(|error| VocabularyLoadError::Block {
        version: version.to_owned(),
        error,
    })?;
    let existing = existing_paths(block, &parsed);
    if !existing.is_empty() {
        let mut revision = integration_head(manifest, version)?;
        let mut fallback = fallback;
        let mut missing = Vec::new();
        for (name, path) in existing {
            let mut held = vcs.path_at(root, &revision, &path);
            if let (Err(PortError::NotFound(_)), Some(default)) = (&held, fallback.take()) {
                // The integration branch is not cut yet: the default branch holds the paths.
                default.clone_into(&mut revision);
                held = vcs.path_at(root, &revision, &path);
            }
            match held {
                Ok(true) => {}
                Ok(false) => missing.push((name, path)),
                Err(error) => return Err(VocabularyLoadError::Vcs(error.to_string())),
            }
        }
        if !missing.is_empty() {
            return Err(VocabularyLoadError::MissingPaths { missing, revision });
        }
    }
    Ok(parsed)
}

/// The refusal that names every missing `existing` path of `version`'s design, when there is one:
/// [`release_vocabulary_of`] run for the signing of a design and for `spawn start`, which stop
/// only for this. Any other answer (an unsigned design, a block that does not read) is left to
/// the plan's own check and gives `None`.
pub fn missing_paths_refusal(
    root: &Path,
    manifest: &Manifest,
    vcs: &dyn Vcs,
    version: &str,
    design: Design,
    fallback: Option<&str>,
) -> Option<String> {
    match release_vocabulary_of(root, manifest, vcs, version, design, fallback) {
        Err(error @ VocabularyLoadError::MissingPaths { .. }) => Some(error.to_string()),
        _ => None,
    }
}

/// The design document of `version` as it reads now, whole; `None` when it cannot be read.
///
/// `plan file` hashes it into the plan record (I8, D17).
pub fn design_text(root: &Path, manifest: &Manifest, version: &str) -> Option<String> {
    let folder = ReleaseFolder::of(root, manifest, version);
    std::fs::read_to_string(folder.design_document()).ok()
}

/// The shape of each name of the design's vocabulary block that has a signature, by name: what an
/// interface ticket writes for it (D11). A design with no block, or a block that does not read,
/// gives none; [`release_vocabulary`] has refused those before a plan is filed.
pub fn vocabulary_shapes(design: &str) -> BTreeMap<Name, String> {
    let blocks = vocabulary_blocks(design);
    let Some(table) = blocks
        .first()
        .and_then(|block| block.parse::<toml::Table>().ok())
    else {
        return BTreeMap::new();
    };
    let Some(names) = table.get("names").and_then(toml::Value::as_table) else {
        return BTreeMap::new();
    };
    names
        .iter()
        .filter_map(|(name, entry)| {
            let shape = entry.get("signature")?.as_str()?;
            Some((Name::from(name.as_str()), shape.to_owned()))
        })
        .collect()
}

/// The vocabulary of a design's text as the file reads, for the brief (D19, ruling #1465): its one
/// block read by [`vocabulary::parse`], with no signature or path check. A design with no block,
/// several, or one that does not read gives an empty vocabulary: the brief then lists each area
/// bare.
pub fn design_vocabulary(design: &str) -> Vocabulary {
    match vocabulary_blocks(design).as_slice() {
        [block] => vocabulary::parse(block).unwrap_or_default(),
        _ => Vocabulary::default(),
    }
}

/// The text inside each ```` ```toml vocabulary ```` fence of `text`, in order. A fence never
/// closed runs to the end.
fn vocabulary_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut open: Option<Vec<&str>> = None;
    for line in text.lines() {
        match open.as_mut() {
            Some(lines) if line.trim_end() == CLOSING_FENCE => {
                blocks.push(lines.join("\n"));
                open = None;
            }
            Some(lines) => lines.push(line),
            None if line.trim_end() == VOCABULARY_FENCE => open = Some(Vec::new()),
            None => {}
        }
    }
    if let Some(lines) = open {
        blocks.push(lines.join("\n"));
    }
    blocks
}

/// Each name of `parsed` that has an `existing` path in `block`, with that path, by name.
///
/// The parsed vocabulary keeps the names alone, so the paths are read from the block again; the
/// block already parsed, so every entry is a table of known keys.
fn existing_paths(block: &str, parsed: &Vocabulary) -> Vec<(String, String)> {
    let Ok(table) = block.parse::<toml::Table>() else {
        return Vec::new();
    };
    let Some(names) = table.get("names").and_then(toml::Value::as_table) else {
        return Vec::new();
    };
    names
        .iter()
        .filter(|(name, _)| parsed.existing.contains(&Name::from(name.as_str())))
        .filter_map(|(name, entry)| {
            let path = entry.get("existing")?.as_str()?;
            Some((name.clone(), path.to_owned()))
        })
        .collect()
}

/// The integration branch of `version`, which names the head the paths are looked for at.
fn integration_head(manifest: &Manifest, version: &str) -> Result<String, VocabularyLoadError> {
    let pattern: &str = manifest.branches.integration.as_ref();
    if pattern.contains("{task}") || pattern.contains("{epic}") {
        return Err(VocabularyLoadError::IntegrationPattern(pattern.to_owned()));
    }
    Ok(pattern.replace(VERSION_PLACEHOLDER, version))
}

#[cfg(test)]
mod tests;
