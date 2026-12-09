//! The comments both issue boards (GitHub's and Forgejo's) write and read back: claims,
//! heartbeats, status reports, rulings, escalations and signatures, and what an epic's or a
//! task's comments say when read together. The board on disk writes the same texts.
//!
//! Claims and heartbeats are plain lines a person can read:
//! `claimed by <instance> at <rfc3339>` and `heartbeat <instance> <rfc3339>`.
//! Reports, rulings and signatures open with an HTML comment marker, invisible on the page,
//! so the adapter finds its own comment again.

use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;

use crate::domain::plan::record::GraphHash;
use crate::domain::{
    CHALLENGER_ROLE, EpicRecord, Escalation, EscalationReason, Escalator, Instance, InstanceName,
    PLANNING_ROLE, PlanAgain, RecordComment, Replan, RulingBy, RulingRecord, RulingText, ScopeLine,
    Signature, TicketId, report_graph, stale_challenges,
};
use crate::ports::{ClaimRecord, Login, PortError};

/// A comment that is not a claim or a heartbeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("not a claim or heartbeat line")]
pub(super) struct NotANote;

/// A lease line: who claimed or touched a task, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum LeaseNote {
    /// `claimed by <instance> at <rfc3339>`.
    Claim {
        /// The new holder.
        instance: Instance,
        /// When.
        at: SystemTime,
    },
    /// `heartbeat <instance> <rfc3339>`.
    Heartbeat {
        /// The holder.
        instance: Instance,
        /// When.
        at: SystemTime,
    },
}

const CLAIM_PREFIX: &str = "claimed by ";
const CLAIM_TIME_SEPARATOR: &str = " at ";
const HEARTBEAT_PREFIX: &str = "heartbeat ";

impl fmt::Display for LeaseNote {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Claim { instance, at } => write!(
                formatter,
                "{CLAIM_PREFIX}{instance}{CLAIM_TIME_SEPARATOR}{}",
                humantime::format_rfc3339_seconds(*at)
            ),
            Self::Heartbeat { instance, at } => write!(
                formatter,
                "{HEARTBEAT_PREFIX}{instance} {}",
                humantime::format_rfc3339_seconds(*at)
            ),
        }
    }
}

impl FromStr for LeaseNote {
    type Err = NotANote;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let line = text.trim();
        if let Some(rest) = line.strip_prefix(CLAIM_PREFIX) {
            let (instance, at) = rest.rsplit_once(CLAIM_TIME_SEPARATOR).ok_or(NotANote)?;
            let claim = Self::Claim {
                instance: parse_instance(instance)?,
                at: parse_time(at)?,
            };
            return Ok(claim);
        }
        let rest = line.strip_prefix(HEARTBEAT_PREFIX).ok_or(NotANote)?;
        let (instance, at) = rest.rsplit_once(' ').ok_or(NotANote)?;
        let heartbeat = Self::Heartbeat {
            instance: parse_instance(instance)?,
            at: parse_time(at)?,
        };
        Ok(heartbeat)
    }
}

/// Reads an instance back from its display form.
fn parse_instance(text: &str) -> Result<Instance, NotANote> {
    text.parse().map_err(|_| NotANote)
}

fn parse_time(text: &str) -> Result<SystemTime, NotANote> {
    humantime::parse_rfc3339(text.trim()).map_err(|_| NotANote)
}

/// The comment that records `instance` letting go of a task: `released from <instance> at <rfc3339>`.
pub(super) fn release_line(instance: &Instance, at: SystemTime) -> String {
    format!(
        "released from {instance} at {}",
        humantime::format_rfc3339_seconds(at)
    )
}

/// The first line of an instance's status report on a task.
pub(super) fn report_marker(instance: &Instance) -> String {
    format!("<!-- zaf:report {instance} -->")
}

/// The comment a report under `marker` replaces: the first that opens with it and is by one of
/// `trusted`'s logins. Any other login's comment, or one whose author the board does not know,
/// is not the report (D27). `trusted` is asked at most once, and only when a comment with an
/// author opens with the marker.
pub(super) fn existing_report<'a, C>(
    marker: &str,
    comments: impl IntoIterator<Item = (C, &'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<C>, PortError> {
    first_trusted(marker, comments, trusted)
}

/// The first comment that opens with `marker` and is by one of `trusted`'s logins.
fn first_trusted<'a, C>(
    marker: &str,
    comments: impl IntoIterator<Item = (C, &'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<C>, PortError> {
    let mut trust = Trust {
        ask: Some(trusted),
        logins: Vec::new(),
    };
    for (comment, body, author) in comments {
        if unmarked(marker, body).is_some() && trust.holds(author)? {
            return Ok(Some(comment));
        }
    }
    Ok(None)
}

/// The instance whose status report a comment is, when it opens with a report marker.
pub(super) fn report_author(comment: &str) -> Option<Instance> {
    let first_line = comment.lines().next()?.trim_end();
    let instance = first_line
        .strip_prefix("<!-- zaf:report ")?
        .strip_suffix(" -->")?;
    instance.parse().ok()
}

/// The instance whose exit a comment records, when it opens with an exit marker:
/// `<!-- zaf:exit <instance> <status> -->`, the status being one word.
pub(super) fn exit_author(comment: &str) -> Option<Instance> {
    let first_line = comment.lines().next()?.trim_end();
    let inner = first_line
        .strip_prefix("<!-- zaf:exit ")?
        .strip_suffix(" -->")?;
    let (instance, _status) = inner.rsplit_once(' ')?;
    instance.parse().ok()
}

/// What a signature comment says under its marker.
pub(super) const SIGNATURE_TEXT: &str = "Signed: zaf plans and builds this epic as its body reads now. \
     An edit to the body voids this signature until the epic is signed again.";

/// The first line of a signature: `<!-- zaf:signature sha256=<hex> at=<rfc3339> -->`.
pub(super) fn signature_marker(signature: &Signature) -> String {
    format!(
        "<!-- zaf:signature sha256={} at={} -->",
        signature.hash,
        humantime::format_rfc3339_seconds(signature.at)
    )
}

/// The signature a comment records, when it opens with a signature marker that reads.
pub(super) fn read_signature(comment: &str) -> Option<Signature> {
    let first_line = comment.lines().next()?.trim_end();
    let inner = first_line
        .strip_prefix("<!-- zaf:signature ")?
        .strip_suffix(" -->")?;
    let (hash, at) = inner.split_once(' ')?;
    Some(Signature {
        hash: hash.strip_prefix("sha256=")?.parse().ok()?,
        at: parse_time(at.strip_prefix("at=")?).ok()?,
    })
}

/// The first line of the ruling on a question.
pub(super) const RULING_MARKER: &str = "<!-- zaf:ruling -->";

/// The first line of a pull request's hand-off comment.
pub(super) const HANDOFF_MARKER: &str = "<!-- zaf:handoff -->";

/// A comment body that opens with `marker` on its own line.
pub(super) fn marked(marker: &str, body: &str) -> String {
    format!("{marker}\n{body}")
}

/// The text after `marker`, when the comment opens with it.
pub(super) fn unmarked<'a>(marker: &str, comment: &'a str) -> Option<&'a str> {
    let (first_line, rest) = comment.split_once('\n').unwrap_or((comment, ""));
    (first_line.trim_end() == marker).then_some(rest)
}

/// A forge board's ruling on a question: the first comment that opens with [`RULING_MARKER`] and
/// is by one of `trusted`'s logins. Any other login's comment, or one whose author the board does
/// not know, is a plain comment (D27). `trusted` is asked at most once, and only when a comment
/// with an author opens with the marker.
pub(super) fn trusted_ruling<'a, C>(
    comments: impl IntoIterator<Item = (C, &'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<C>, PortError> {
    first_trusted(RULING_MARKER, comments, trusted)
}

/// The text of the ruling among a forge question's comments (see [`trusted_ruling`]), when one
/// was recorded: what follows its machine lines, so a second mark never makes a ruling differ
/// from itself.
pub(super) fn recorded_ruling<'a>(
    comments: impl IntoIterator<Item = (&'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<String>, PortError> {
    let comments = comments
        .into_iter()
        .map(|(body, author)| (body, body, author));
    let ruling = trusted_ruling(comments, trusted)?;
    Ok(ruling.and_then(read_ruling_comment).map(|read| read.text))
}

/// The opening of the machine line that names who ruled (design 0.6.2, I2).
const RULING_BY_PREFIX: &str = "<!-- zaf:by ";

/// The opening of the machine line that asks for a re-plan of an epic (design 0.6.2, I2).
const RULING_REPLAN_PREFIX: &str = "<!-- zaf:replan #";

/// The close of a machine line.
const MACHINE_LINE_END: &str = " -->";

/// The line of a ruling's text that says what a re-plan is for (D12).
const REPLAN_SCOPE_LABEL: &str = "Re-plan scope:";

/// The machine line that asks for a re-plan of `epic` (design 0.6.2, I2).
pub(super) fn replan_line(epic: TicketId) -> String {
    format!("{RULING_REPLAN_PREFIX}{}{MACHINE_LINE_END}", epic.get())
}

/// The comment that records `record` on a forge board: [`RULING_MARKER`], then the `by` line when
/// a Bookkeeper ruled and the `replan` line when it asks for one, then the text (I2).
pub(super) fn ruling_comment(record: &RulingRecord) -> String {
    let mut lines = vec![RULING_MARKER.to_owned()];
    if let RulingBy::Bookkeeper(name) = &record.by {
        lines.push(format!("{RULING_BY_PREFIX}{name}{MACHINE_LINE_END}"));
    }
    if let Some(replan) = &record.replan {
        lines.push(replan_line(replan.epic));
    }
    lines.push(record.text.as_str().to_owned());
    lines.join("\n")
}

/// The body of a ruling's change on disk: the `replan` line when given, then the text.
pub(super) fn ruling_body(record: &RulingRecord) -> String {
    match &record.replan {
        Some(replan) => format!("{}\n{}", replan_line(replan.epic), record.text.as_str()),
        None => record.text.as_str().to_owned(),
    }
}

/// The text of a ruling on disk, where the `replan` line opens it: the text after that line.
pub(super) fn ruling_text_on_disk(stored: &str) -> &str {
    let (first, rest) = stored.split_once('\n').unwrap_or((stored, ""));
    let is_replan = first
        .trim()
        .strip_prefix(RULING_REPLAN_PREFIX)
        .and_then(|inner| inner.strip_suffix(MACHINE_LINE_END))
        .is_some_and(|epic| epic.trim().parse::<TicketId>().is_ok());
    if is_replan {
        rest.trim()
    } else {
        stored.trim()
    }
}

/// A ruling comment as written, before any login is trusted with its marks.
struct RulingComment {
    by: Option<InstanceName>,
    replan: Option<TicketId>,
    text: String,
}

/// Reads a comment that opens with [`RULING_MARKER`]: the `by` and `replan` machine lines that
/// follow it, then the text. A line of either kind that does not read is not a mark, and the
/// reading stops there.
fn read_ruling_comment(comment: &str) -> Option<RulingComment> {
    let mut rest = unmarked(RULING_MARKER, comment)?;
    let (mut by, mut replan) = (None, None);
    loop {
        let (line, after) = rest.split_once('\n').unwrap_or((rest, ""));
        let line = line.trim();
        if let Some(name) = line
            .strip_prefix(RULING_BY_PREFIX)
            .and_then(|inner| inner.strip_suffix(MACHINE_LINE_END))
            && by.is_none()
        {
            by = Some(InstanceName::from(name.trim()));
        } else if let Some(epic) = line
            .strip_prefix(RULING_REPLAN_PREFIX)
            .and_then(|inner| inner.strip_suffix(MACHINE_LINE_END))
            .and_then(|epic| epic.trim().parse::<TicketId>().ok())
            && replan.is_none()
        {
            replan = Some(epic);
        } else {
            break;
        }
        rest = after;
    }
    Some(RulingComment {
        by,
        replan,
        text: rest.trim().to_owned(),
    })
}

/// The ruling the first of `comments` (each with the login that posted it) that opens with
/// [`RULING_MARKER`] records. The `by` and `replan` marks count only from a
/// trusted login; any other login's ruling reads as a plain ruling by the Engineer, and one with
/// no mark is the Engineer's (D12, D14). A re-plan needs a Bookkeeper's ruling and its
/// `Re-plan scope:` line. `trusted` is asked at most once, and only when the comment has a mark
/// and an author.
pub(super) fn recorded_ruling_record<'a>(
    comments: impl IntoIterator<Item = (&'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<RulingRecord>, PortError> {
    let Some((comment, author)) = comments
        .into_iter()
        .find_map(|(body, author)| read_ruling_comment(body).map(|read| (read, author)))
    else {
        return Ok(None);
    };
    let marked = comment.by.is_some() || comment.replan.is_some();
    let counts = marked && {
        let mut trust = Trust {
            ask: Some(trusted),
            logins: Vec::new(),
        };
        trust.holds(author)?
    };
    let RulingComment { by, replan, text } = comment;
    let (by, replan) = match (counts, by) {
        (true, Some(name)) => (RulingBy::Bookkeeper(name), replan),
        _ => (RulingBy::Engineer, None),
    };
    let replan = replan.and_then(|epic| {
        let scope = text
            .lines()
            .find_map(|line| line.trim().strip_prefix(REPLAN_SCOPE_LABEL))?
            .trim();
        (!scope.is_empty()).then(|| Replan {
            epic,
            scope: ScopeLine::from(scope),
        })
    });
    Ok(Some(RulingRecord {
        text: RulingText::from(text),
        by,
        replan,
    }))
}

/// The role whose instance's name in a ruling's header makes it the Bookkeeper's.
const BOOKKEEPER_ROLE: &str = "bookkeeper";

/// The ruling a ruling change on disk records: `stored` is its body ([`ruling_body`]), `by` the
/// instance its header names, `author` the login that wrote it. It is read as the comment a
/// forge board would hold, so one rule, [`recorded_ruling_record`], decides whether the marks
/// count: from a trusted login alone. A header that names an instance of another role (any
/// write through the broker names its instance) is no ruler: the ruling is the Engineer's.
pub(super) fn recorded_ruling_on_disk(
    stored: &str,
    by: Option<&InstanceName>,
    author: &Login,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<RulingRecord, PortError> {
    let by = by.filter(|name| {
        name.as_str()
            .parse::<Instance>()
            .is_ok_and(|instance| instance.role.as_str() == BOOKKEEPER_ROLE)
    });
    let mut comment = RULING_MARKER.to_owned();
    if let Some(name) = by {
        comment.push_str(&format!("\n{RULING_BY_PREFIX}{name}{MACHINE_LINE_END}"));
    }
    comment.push('\n');
    comment.push_str(stored);
    recorded_ruling_record([(comment.as_str(), Some(author))], trusted)?.ok_or_else(|| {
        PortError::Backend("a ruling change on disk does not read as a ruling".to_owned())
    })
}

/// The first line of an escalation's comment (design 0.6.2, D13 and I3).
pub(super) const ESCALATION_MARKER: &str = "<!-- zaf:escalation -->";

/// The `By:` of an escalation zaf made itself.
const BY_ZAF: &str = "zaf";

/// The `Rests on:` of an escalation that rests on no question.
const RESTS_ON_NOTHING: &str = "none";

/// The comment that records `escalation`: [`ESCALATION_MARKER`], then its `By:`, `Why:`,
/// `Recommended:` and `Rests on:` lines (I3). An escalation one of whose texts breaks a line is
/// refused, as [`PortError::Rejected`]: its mark gives each one line, and could not read it back.
pub(super) fn escalation_comment(
    question: TicketId,
    escalation: &Escalation,
) -> Result<String, PortError> {
    if escalation.breaks_a_line() {
        let broken_line_error = PortError::Rejected(format!(
            "the escalation of {question} has a line break in who escalated it, why or the \
             recommended answer; each is one line"
        ));
        return Err(broken_line_error);
    }
    let by = match &escalation.by {
        Escalator::Bookkeeper(name) => name.as_str(),
        Escalator::Zaf => BY_ZAF,
    };
    let rests_on = if escalation.rests_on.is_empty() {
        RESTS_ON_NOTHING.to_owned()
    } else {
        let questions: Vec<String> = escalation
            .rests_on
            .iter()
            .map(ToString::to_string)
            .collect();
        questions.join(", ")
    };
    let lines = format!(
        "By: {by}\nWhy: {}\nRecommended: {}\nRests on: {rests_on}",
        escalation.reason.as_str().trim(),
        escalation.recommended.as_str().trim(),
    );
    Ok(marked(ESCALATION_MARKER, &lines))
}

/// The escalation a comment records, when it opens with [`ESCALATION_MARKER`] and its `By:`,
/// `Why:` and `Recommended:` lines read; `Rests on:` may be missing, for none. A comment that
/// opens with the marker but does not read is none: its question's label still holds it
/// escalated (D13).
pub(super) fn read_escalation(comment: &str) -> Option<Escalation> {
    let rest = unmarked(ESCALATION_MARKER, comment)?;
    let (mut by, mut why, mut recommended, mut rests_on) = (None, None, None, None);
    for line in rest.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let (key, value) = line.split_once(':')?;
        let value = value.trim();
        let slot = match key {
            "By" => &mut by,
            "Why" => &mut why,
            "Recommended" => &mut recommended,
            "Rests on" => &mut rests_on,
            _ => return None,
        };
        if slot.replace(value).is_some() {
            return None;
        }
    }
    let by = match by? {
        "" => return None,
        BY_ZAF => Escalator::Zaf,
        name => Escalator::Bookkeeper(InstanceName::from(name)),
    };
    let rests_on = match rests_on.unwrap_or(RESTS_ON_NOTHING) {
        "" | RESTS_ON_NOTHING => Vec::new(),
        listed => listed
            .split(',')
            .map(|question| question.trim().parse::<TicketId>().ok())
            .collect::<Option<Vec<TicketId>>>()?,
    };
    Some(Escalation {
        by,
        reason: EscalationReason::from(why?),
        recommended: RulingText::from(recommended?),
        rests_on,
    })
}

/// The escalation a question's comments record, each with the login that posted it, when it
/// is labelled `escalated`: the first that reads from a trusted login. With none, the question
/// is still escalated, by [`Escalation::not_recorded`]: zaf fails closed (D13). `trusted` is
/// asked at most once, and only when a comment with an author opens with the marker.
pub(super) fn escalation_of<'a>(
    comments: impl IntoIterator<Item = (&'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Escalation, PortError> {
    Ok(recorded_escalation(comments, trusted)?.unwrap_or_else(Escalation::not_recorded))
}

/// The first escalation among a question's comments that reads from a trusted login (see
/// [`escalation_of`]); none when no such comment is there.
pub(super) fn recorded_escalation<'a>(
    comments: impl IntoIterator<Item = (&'a str, Option<&'a Login>)>,
    trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
) -> Result<Option<Escalation>, PortError> {
    let mut trust = Trust {
        ask: Some(trusted),
        logins: Vec::new(),
    };
    for (body, author) in comments {
        if let Some(escalation) = read_escalation(body)
            && trust.holds(author)?
        {
            return Ok(Some(escalation));
        }
    }
    Ok(None)
}

/// What escalating a question with `escalation` must write, given the escalation already
/// recorded on it (see [`recorded_escalation`]): the comment, when none is recorded; nothing,
/// when the same one is; and a different one is a [`PortError::Conflict`], as a different ruling
/// is. The label is put on either way, so a comment left without its label is mended.
pub(super) fn escalation_to_write(
    question: TicketId,
    escalation: &Escalation,
    recorded: Option<Escalation>,
) -> Result<Option<String>, PortError> {
    let comment = escalation_comment(question, escalation)?;
    match recorded {
        None => Ok(Some(comment)),
        Some(existing) if Some(existing.clone()) == read_escalation(&comment) => Ok(None),
        Some(_) => Err(PortError::Conflict(format!(
            "{question} is already escalated with a different escalation"
        ))),
    }
}

/// The live claim on `task`, read from its comments oldest first, while it is `claimed`: the
/// latest claim line, touched by the holder's later heartbeats. `None` while the task is not
/// claimed, or when no claim line reads.
pub(super) fn live_claim<'a>(
    task: TicketId,
    claimed: bool,
    comments: impl IntoIterator<Item = &'a str>,
) -> Option<ClaimRecord> {
    if !claimed {
        return None;
    }
    let notes: Vec<LeaseNote> = comments
        .into_iter()
        .filter_map(|comment| comment.parse::<LeaseNote>().ok())
        .collect();
    let claim_index = notes
        .iter()
        .rposition(|note| matches!(note, LeaseNote::Claim { .. }))?;
    let LeaseNote::Claim { instance, at } = &notes[claim_index] else {
        return None;
    };
    let heartbeat = notes[claim_index..]
        .iter()
        .filter_map(|note| match note {
            LeaseNote::Heartbeat { instance: by, at } if by == instance => Some(*at),
            _ => None,
        })
        .fold(*at, SystemTime::max);
    let record = ClaimRecord {
        task,
        instance: instance.clone(),
        heartbeat,
    };
    Some(record)
}

/// The claim on `task` (see [`live_claim`]), which must belong to `instance`: no claim, or one
/// held by another instance, is a [`PortError::Conflict`].
pub(super) fn held_by(
    task: TicketId,
    claim: Option<ClaimRecord>,
    instance: &Instance,
) -> Result<ClaimRecord, PortError> {
    let claim = claim.ok_or_else(|| PortError::Conflict(format!("{task} has no claim")))?;
    if claim.instance != *instance {
        let held_by_other_error =
            PortError::Conflict(format!("{task} is held by {}", claim.instance));
        return Err(held_by_other_error);
    }
    Ok(claim)
}

/// What an epic's comments say about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EpicNotes {
    /// The signature of the latest signature comment a trusted login posted.
    pub signature: Option<Signature>,
    /// When the latest planning instance's exit marker that a trusted login posted was posted.
    pub planned_at: Option<SystemTime>,
    /// Each challenger instance's status report on it that a trusted login posted, oldest
    /// first, as its last line's hash: none for a report with no `graph sha256:<hex>` last
    /// line, and for one posted before the latest plan record (see [`stale_challenges`]).
    pub challengers: Vec<Option<GraphHash>>,
    /// The plan records a trusted login posted, in posting order, each with its filing mark.
    pub records: Vec<EpicRecord>,
    /// The latest plan-again mark a trusted login posted.
    pub plan_again: Option<PlanAgain>,
}

/// A comment on an epic as the notes read it: its text, when it was posted and who posted it,
/// each when the board tells.
pub(super) type EpicComment<'a> = (&'a str, Option<SystemTime>, Option<&'a Login>);

/// The trusted logins of one read: asked at most once, and only when a comment that has an
/// author needs them.
struct Trust<F> {
    ask: Option<F>,
    logins: Vec<Login>,
}

impl<F: FnOnce() -> Result<Vec<Login>, PortError>> Trust<F> {
    /// Whether `author` is a trusted login; a comment with no author the board knows is by none.
    fn holds(&mut self, author: Option<&Login>) -> Result<bool, PortError> {
        let Some(author) = author else {
            return Ok(false);
        };
        if let Some(ask) = self.ask.take() {
            self.logins = ask()?;
        }
        Ok(self.logins.contains(author))
    }
}

impl EpicNotes {
    /// Reads an epic's comments, oldest first, each with when it was posted and by whom, when
    /// the board tells.
    ///
    /// A signature, a planning exit marker, a challenger's report, a plan record, a filing mark or
    /// a plan-again mark counts only when its author is one of `trusted`'s logins: a comment that
    /// reads as one but has another author, or none the board knows, is ignored (M9, I8).
    /// `trusted` is asked at most once, and only when a comment with an author reads as one of
    /// those.
    pub(super) fn read<'a>(
        comments: impl IntoIterator<Item = EpicComment<'a>>,
        trusted: impl FnOnce() -> Result<Vec<Login>, PortError>,
    ) -> Result<Self, PortError> {
        let mut notes = Self {
            signature: None,
            planned_at: None,
            challengers: Vec::new(),
            records: Vec::new(),
            plan_again: None,
        };
        let mut trust = Trust {
            ask: Some(trusted),
            logins: Vec::new(),
        };
        for (body, posted, author) in comments {
            if let Some(signature) = read_signature(body)
                && trust.holds(author)?
            {
                notes.signature = Some(signature);
            }
            if let Some(comment) = RecordComment::read(body)
                && trust.holds(author)?
            {
                if matches!(comment, RecordComment::Record(_)) {
                    stale_challenges(&mut notes.challengers);
                }
                comment.file_into(&mut notes.records, posted);
            }
            if let Some(mark) = posted.and_then(|posted| PlanAgain::read(body, posted))
                && trust.holds(author)?
            {
                notes.plan_again = Some(mark);
            }
            let planned =
                exit_author(body).is_some_and(|author| author.role.as_str() == PLANNING_ROLE);
            if planned
                && let Some(posted) = posted
                && trust.holds(author)?
            {
                notes.planned_at = Some(posted);
            }
            let challenged =
                report_author(body).is_some_and(|author| author.role.as_str() == CHALLENGER_ROLE);
            if challenged && trust.holds(author)? {
                notes.challengers.push(report_graph(body));
            }
        }
        Ok(notes)
    }
}
