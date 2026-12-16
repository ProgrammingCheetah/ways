//! The record a build's start writes of where it is, `<state>/start.json` (0.6.5 design D2, I7).

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use crate::adapters::process;
use crate::domain::{ReleaseVersion, TestName};
use crate::ports::Holder;

/// The record's file in the state folder.
const FILE: &str = "start.json";

/// The step a start is at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartStep {
    /// Opening the version's integration branch.
    OpeningBranch,
    /// Running the gate on the branch.
    CheckingBase,
    /// Putting the signed papers on the branch.
    PlacingPapers,
    /// The scheduler is up.
    Up,
}

impl StartStep {
    /// The step as the start says it: "opening the branch".
    pub fn label(self) -> &'static str {
        match self {
            Self::OpeningBranch => "opening the branch",
            Self::CheckingBase => "checking the base",
            Self::PlacingPapers => "placing the papers",
            Self::Up => "up",
        }
    }

    /// The step as the file keeps it.
    fn word(self) -> &'static str {
        match self {
            Self::OpeningBranch => "opening-branch",
            Self::CheckingBase => "checking-base",
            Self::PlacingPapers => "placing-papers",
            Self::Up => "up",
        }
    }

    fn from_word(word: &str) -> Option<Self> {
        [
            Self::OpeningBranch,
            Self::CheckingBase,
            Self::PlacingPapers,
            Self::Up,
        ]
        .into_iter()
        .find(|step| step.word() == word)
    }
}

/// How a start ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartEnd {
    /// The build started.
    Up,
    /// The start was refused.
    Refused {
        /// Why.
        why: String,
        /// The failing tests the gate's output names; empty when it names none.
        failing: Vec<TestName>,
        /// The file holding the gate's output, when a gate ran.
        output: Option<PathBuf>,
    },
}

/// One start of a version's build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartRecord {
    /// The version being started.
    pub version: ReleaseVersion,
    /// The process that runs the start.
    pub process: Holder,
    /// The step it is at, or was at when it ended.
    pub step: StartStep,
    /// Since when the record says so.
    pub since: SystemTime,
    /// How it ended; none while it runs, and when its process died with no end written.
    pub end: Option<StartEnd>,
}

/// The start record in `state_dir`; none when there is none, or it does not read.
///
/// The process is checked: a record with no end whose process is gone reads as refused, with
/// "the start died while <step>".
pub fn read(state_dir: &Path) -> Option<StartRecord> {
    read_with(state_dir, &process::alive)
}

pub(crate) fn read_with(state_dir: &Path, alive: &dyn Fn(&Holder) -> bool) -> Option<StartRecord> {
    let text = std::fs::read_to_string(state_dir.join(FILE)).ok()?;
    let mut record = parse(&text)?;
    if record.end.is_none() && !alive(&record.process) {
        record.end = Some(StartEnd::Refused {
            why: format!("the start died while {}", record.step.label()),
            failing: Vec::new(),
            output: None,
        });
    }
    Some(record)
}

/// Writes `record` whole in `state_dir`: a temporary file in the same folder, renamed into place,
/// so a cut write leaves the old record or the new one, never half.
pub fn write(state_dir: &Path, record: &StartRecord) -> io::Result<()> {
    std::fs::create_dir_all(state_dir)?;
    let temporary = state_dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    let written = std::fs::File::create(&temporary).and_then(|mut file| {
        file.write_all(render(record).as_bytes())?;
        file.sync_all()
    });
    written
        .and_then(|()| std::fs::rename(&temporary, state_dir.join(FILE)))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temporary);
        })
}

fn render(record: &StartRecord) -> String {
    let end = match &record.end {
        None => Value::Null,
        Some(StartEnd::Up) => json!({ "kind": "up" }),
        Some(StartEnd::Refused {
            why,
            failing,
            output,
        }) => json!({
            "kind": "refused",
            "why": why,
            "failing": failing.iter().map(AsRef::<str>::as_ref).collect::<Vec<&str>>(),
            "output": output.as_ref().map(|path| path.display().to_string()),
        }),
    };
    let since = record
        .since
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    json!({
        "version": AsRef::<str>::as_ref(&record.version),
        "process": record.process.to_string(),
        "step": record.step.word(),
        "since_ms": u64::try_from(since).unwrap_or(0),
        "end": end,
    })
    .to_string()
}

fn parse(text: &str) -> Option<StartRecord> {
    let value: Value = serde_json::from_str(text).ok()?;
    let end = match value.get("end")? {
        Value::Null => None,
        end => Some(match end.get("kind")?.as_str()? {
            "up" => StartEnd::Up,
            "refused" => StartEnd::Refused {
                why: end.get("why")?.as_str()?.to_owned(),
                failing: end
                    .get("failing")?
                    .as_array()?
                    .iter()
                    .map(|name| name.as_str().map(|name| TestName::from(name.to_owned())))
                    .collect::<Option<Vec<_>>>()?,
                output: end.get("output")?.as_str().map(PathBuf::from),
            },
            _ => return None,
        }),
    };
    Some(StartRecord {
        version: ReleaseVersion::from(value.get("version")?.as_str()?),
        process: Holder::parse(value.get("process")?.as_str()?)?,
        step: StartStep::from_word(value.get("step")?.as_str()?)?,
        since: UNIX_EPOCH + Duration::from_millis(value.get("since_ms")?.as_u64()?),
        end,
    })
}

#[cfg(test)]
mod tests;
