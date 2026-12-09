//! Doctor's container lines (0.6.1 D13), for a manifest with `[container]`: one line each for
//! the runtime, its rootless mode, the image, and `claude --version` and `zaf --version` inside
//! the image. A missing runtime or image, or a tool that fails inside, fails the report; a
//! rootful runtime warns. A macOS host gets one failing line, naming it unsupported for now,
//! and is not probed: the zaf binary mounted inside must be Linux's.
//!
//! Container mode needs zaf's own login (D69): without a saved one, or with one that cannot be
//! read, a last line fails the report on any host; with one, no line. The caller reads it through
//! [`crate::app::login::status`]; doctor never reads the token (single responsibility).
//!
//! Doctor reads through [`ContainerProbe`], never the runtime's command line (dependency
//! inversion), and takes the host's OS as an argument the command line reads once (ruling #1664).

use crate::app::login::ModelLogin;
use crate::domain::screen::{Line, Meaning};
use crate::manifest::ContainerSection;
use crate::ports::{ContainerProbe, PortError, Probes};

use super::paint::{bold, piece};

/// The OS name, as `std::env::consts::OS` gives it, of a host containers do not run on yet.
pub const MACOS: &str = "macos";

/// The container of `[container]`, checked.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ContainerCheck {
    /// The runtime `[container] runtime` names.
    pub runtime: String,
    /// The image `[container] image` names.
    pub image: String,
    /// The host's OS when containers do not run on it yet; then nothing was probed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unsupported_os: Option<String>,
    /// What the runtime answered; none on an unsupported host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub probes: Option<Probes>,
    /// Why zaf's own login does not serve a container; none with a saved login.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_failure: Option<String>,
}

/// Checks `section`'s runtime and image through `probe`, on a host whose OS is `os`, and that
/// `login`, what [`crate::app::login::status`] answered, holds a saved one.
pub fn check(
    section: &ContainerSection,
    probe: &dyn ContainerProbe,
    os: &str,
    login: Result<Option<ModelLogin>, PortError>,
) -> ContainerCheck {
    let unsupported = os == MACOS;
    ContainerCheck {
        runtime: section.runtime.to_string(),
        image: section.image.to_string(),
        unsupported_os: unsupported.then(|| os.to_owned()),
        probes: (!unsupported).then(|| probe.probe(&section.image)),
        login_failure: match login {
            Ok(Some(_)) => None,
            Ok(None) => Some("zaf has no login of its own: run `zaf login save`".to_owned()),
            Err(error) => Some(format!(
                "zaf's login cannot be read ({error}): run `zaf login save`"
            )),
        },
    }
}

impl ContainerCheck {
    /// Whether no line fails the report.
    pub fn passed(&self) -> bool {
        self.painted().iter().all(|(failed, _)| !failed)
    }

    /// Each line, with whether it fails the report: the probes' lines in the order they run,
    /// then the login's when it fails.
    pub(super) fn painted(&self) -> Vec<(bool, Line)> {
        let mut lines = self.probed();
        lines.extend(self.login_failure.as_ref().map(|why| {
            let text = format!("container login: {why}");
            (true, vec![piece(Meaning::Failed, text)])
        }));
        lines
    }

    /// The probes' lines, with whether each fails the report, in the order the probes run.
    fn probed(&self) -> Vec<(bool, Line)> {
        let Some(probes) = self.probes else {
            let os = self.unsupported_os.as_deref().unwrap_or(MACOS);
            return vec![(
                true,
                vec![
                    piece(
                        Meaning::Failed,
                        format!("container: unsupported on {os} for now"),
                    ),
                    piece(
                        Meaning::Dim,
                        ": the zaf binary mounted inside must be Linux's",
                    ),
                ],
            )];
        };
        let runtime = &self.runtime;
        let image = &self.image;
        let mut lines = vec![if probes.runtime {
            (false, ok("container runtime", runtime))
        } else {
            let text = format!("container runtime {runtime}: missing or not answering");
            (true, vec![piece(Meaning::Failed, text)])
        }];
        if !probes.runtime {
            lines.extend(
                ["rootless", "image", "claude", "zaf"]
                    .map(|what| (false, not_checked(what, "no runtime"))),
            );
            return lines;
        }
        lines.push((false, rootless_line(probes.rootless)));
        if !probes.image {
            let text = format!("container image not found: {image}");
            lines.push((true, vec![piece(Meaning::Failed, text)]));
            lines.extend(["claude", "zaf"].map(|what| (false, not_checked(what, "no image"))));
            return lines;
        }
        lines.push((false, ok("container image", image)));
        for (what, runs) in [("claude", probes.claude), ("zaf", probes.zaf)] {
            lines.push(if runs {
                (false, ok(&format!("container {what}"), image))
            } else {
                let text = format!("container {what}: `{what} --version` failed inside {image}");
                (true, vec![piece(Meaning::Failed, text)])
            });
        }
        lines
    }
}

/// `<what>: ok (<detail>)`.
fn ok(what: &str, detail: &str) -> Line {
    vec![
        bold(format!("{what}: ")),
        piece(Meaning::Done, "ok"),
        bold(format!(" ({detail})")),
    ]
}

/// `container <what>: not checked (<why>)`, an aside.
fn not_checked(what: &str, why: &str) -> Line {
    vec![piece(
        Meaning::Dim,
        format!("container {what}: not checked ({why})"),
    )]
}

/// The rootless line: `ok`, or a warning for a runtime that runs rootful or does not say.
fn rootless_line(rootless: Option<bool>) -> Line {
    match rootless {
        Some(true) => vec![bold("container rootless: "), piece(Meaning::Done, "ok")],
        Some(false) => vec![
            bold("container rootless: "),
            piece(Meaning::Waiting, "no, the runtime runs rootful (warning)"),
            piece(
                Meaning::Dim,
                ": code that escapes the container is root on the host",
            ),
        ],
        None => vec![
            bold("container rootless: "),
            piece(
                Meaning::Waiting,
                "unknown, the runtime does not say (warning)",
            ),
        ],
    }
}

#[cfg(test)]
mod tests;
