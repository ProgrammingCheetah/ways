//! Pretty's review of a slice (release 0.6.3, D62): one line per finding, each naming the
//! principle of the project's page on how code is divided that it breaks, and whether it was fixed
//! or asked. Parsed once, here; the verb that posts it and the brief that asks for it call this
//! module and know nothing of the line's form.
//!
//! The line's form, the review's mark and the reading of a page's principles are known here alone.

use super::{Login, TicketId};
use crate::newtype::text_newtype;

text_newtype! {
    /// A principle's name: a `###` heading of the page on how code is divided.
    PrincipleName
}

/// How a finding was settled: fixed in the workspace, or asked as question `#<q>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Settled {
    /// `— fixed`.
    Fixed,
    /// `— asked #<q>`.
    Asked(TicketId),
}

/// One line of a review: `- [<principle>] <file>:<line>: <what> — fixed`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFinding {
    /// The principle the finding breaks.
    pub principle: PrincipleName,
    /// Where: `<file>:<line>`.
    pub place: String,
    /// What is wrong.
    pub what: String,
    /// Whether it was fixed or asked.
    pub settled: Settled,
}

/// A review: its findings, none for the single line `No finding.`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrettyReview {
    /// The findings, in the order written.
    pub findings: Vec<ReviewFinding>,
}

/// The tag a Fast finding carries instead of a principle (D64).
pub const FAST_TAG: &str = "fast";

/// The phase that posts a review: Pretty (`--phase pretty`) or Fast (`--phase fast`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewPhase {
    /// Pretty: each finding names a principle of the page.
    Pretty,
    /// Fast: each finding is tagged `fast`.
    Fast,
}

impl ReviewPhase {
    /// The phase as typed after `--phase`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pretty => "pretty",
            Self::Fast => FAST_TAG,
        }
    }

    /// The tags a finding of this phase may carry: the page's principles for Pretty, `fast` alone
    /// for Fast.
    pub fn tags(self, page_principles: &[PrincipleName]) -> Vec<PrincipleName> {
        match self {
            Self::Pretty => page_principles.to_vec(),
            Self::Fast => vec![PrincipleName::from(FAST_TAG)],
        }
    }
}

impl std::str::FromStr for ReviewPhase {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        match text {
            "pretty" => Ok(Self::Pretty),
            "fast" => Ok(Self::Fast),
            other => Err(format!(
                "`{other}` is not a review phase: use pretty or fast"
            )),
        }
    }
}

const MARK_OPEN: &str = "<!-- zaf:review ";
const MARK_CLOSE: &str = " -->";

/// The first line of a posted review: `<!-- zaf:review <phase> -->`. The one place that knows it.
pub fn review_mark(phase: ReviewPhase) -> String {
    format!("{MARK_OPEN}{}{MARK_CLOSE}", phase.as_str())
}

/// The comment that posts `review` for `phase`: its mark, then its lines as written.
pub fn review_comment(phase: ReviewPhase, review: &str) -> String {
    format!("{}\n{}\n", review_mark(phase), review.trim())
}

/// A posted review read back: its phase and the text under its mark. Only a comment whose
/// `author` is one of `trusted` counts; any other login's, or one with no known author, is none.
pub fn read_review<'a>(
    comment: &'a str,
    author: Option<&Login>,
    trusted: &[Login],
) -> Option<(ReviewPhase, &'a str)> {
    let (first, rest) = comment.split_once('\n').unwrap_or((comment, ""));
    let phase = first
        .trim_end()
        .strip_prefix(MARK_OPEN)?
        .strip_suffix(MARK_CLOSE)?
        .parse()
        .ok()?;
    trusted.contains(author?).then_some((phase, rest))
}

/// The single line of a review with no finding.
const NO_FINDING: &str = "No finding.";

const FORM: &str = "`- [<principle>] <file>:<line>: <what> — fixed|asked #<q>`";

/// Reads `text` as a review whose findings name one of `tags`; one line per refusal when it is
/// not one. A line is `- [<tag>] <file>:<line>: <what> — fixed` or `… — asked #<q>`; a review
/// with none is the single line `No finding.`.
pub fn parse_review(text: &str, tags: &[PrincipleName]) -> Result<PrettyReview, Vec<String>> {
    let lines: Vec<(usize, &str)> = text
        .lines()
        .enumerate()
        .map(|(at, line)| (at + 1, line.trim()))
        .filter(|(_, line)| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(vec![
            "the review is empty: write its findings, or `No finding.`".to_owned(),
        ]);
    }
    if lines.iter().all(|(_, line)| *line == NO_FINDING) {
        return Ok(PrettyReview::default());
    }
    let mut findings = Vec::new();
    let mut refusals = Vec::new();
    for (number, line) in lines {
        match parse_line(line, tags) {
            Ok(finding) => findings.push(finding),
            Err(reason) => refusals.push(format!("line {number}: {reason}")),
        }
    }
    if refusals.is_empty() {
        Ok(PrettyReview { findings })
    } else {
        Err(refusals)
    }
}

fn parse_line(line: &str, tags: &[PrincipleName]) -> Result<ReviewFinding, String> {
    let rest = line
        .strip_prefix("- [")
        .ok_or_else(|| format!("not a finding, which reads {FORM}"))?;
    let (tag, rest) = rest
        .split_once("] ")
        .ok_or_else(|| format!("a finding names its principle in brackets: {FORM}"))?;
    if tag.trim().is_empty() {
        return Err("a finding has no principle".to_owned());
    }
    let principle = PrincipleName::from(tag);
    if !tags.contains(&principle) {
        let known: Vec<&str> = tags.iter().map(PrincipleName::as_str).collect();
        return Err(format!(
            "`{tag}` is not a principle of the page; they are: {}",
            known.join("; ")
        ));
    }
    let (body, settled) = rest
        .rsplit_once(" — ")
        .ok_or_else(|| format!("a finding ends `— fixed` or `— asked #<q>`: {FORM}"))?;
    let settled = match settled.trim() {
        "fixed" => Settled::Fixed,
        asked => asked
            .strip_prefix("asked ")
            .filter(|number| number.starts_with('#'))
            .and_then(|number| number.parse().ok())
            .map(Settled::Asked)
            .ok_or_else(|| format!("`{asked}` is not `fixed` or `asked #<q>`"))?,
    };
    let (place, what) = body
        .split_once(": ")
        .ok_or_else(|| format!("a finding names `<file>:<line>` then `: <what>`: {FORM}"))?;
    let at_line = place.rsplit_once(':').filter(|(file, line)| {
        !file.is_empty() && !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit())
    });
    if at_line.is_none() {
        return Err(format!("`{place}` is not `<file>:<line>`"));
    }
    if what.trim().is_empty() {
        return Err("a finding says what is wrong".to_owned());
    }
    Ok(ReviewFinding {
        principle,
        place: place.to_owned(),
        what: what.trim().to_owned(),
        settled,
    })
}

/// The principles of `page`: the names of its `###` headings, in order, each without its leading
/// number and its trailing parenthesis: `### 1. One reason to change (single responsibility)` is
/// `One reason to change`.
pub fn principles(page: &str) -> Vec<PrincipleName> {
    let mut fenced = false;
    page.lines()
        .filter(|line| {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
            }
            !fenced
        })
        .filter_map(|line| line.strip_prefix("### "))
        .map(principle_name)
        .filter(|name| !name.is_empty())
        .map(PrincipleName::from)
        .collect()
}

fn principle_name(heading: &str) -> &str {
    let heading = heading.trim();
    let digits = heading.bytes().take_while(u8::is_ascii_digit).count();
    let heading = match heading[digits..].strip_prefix('.') {
        Some(rest) if digits > 0 => rest.trim_start(),
        _ => heading,
    };
    match heading.rfind(" (") {
        Some(open) if heading.ends_with(')') => heading[..open].trim_end(),
        _ => heading,
    }
}

#[cfg(test)]
mod tests;
