//! The Deliverables of a release's `understanding.md` (`- **DL<n>.** <words>`), the
//! `Unclear: DL<n>: <why>` flag lines a later document holds, the shape zaf checks in the
//! Understanding and the trace it checks from objectives (or `scope.md`) to the Deliverables.
//!
//! Not the `deliver` action. Pure functions over text: the caller reads the file.
use crate::newtype::text_newtype;

text_newtype! {
    /// A Deliverable's id, as `understanding.md` numbers it: `DL1`, `DL2`…, never reused.
    DeliverableId
}

/// One Deliverable of `understanding.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deliverable {
    /// Its id: `DL<n>`.
    pub id: DeliverableId,
    /// The Engineer's words for it.
    pub words: String,
    /// Whether its line is marked "(dropped)".
    pub dropped: bool,
}

/// Which rows of a document trace to the Deliverables: `O<n>` rows of `objectives.md`, or
/// `S<n>` rows of a small release's `scope.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    /// A row whose first cell is `O<n>`.
    Objective,
    /// A row whose first cell is `S<n>`.
    Scope,
}

/// The marker a dropped Deliverable's line keeps.
const DROPPED: &str = "(dropped)";

/// The heading under which a re-signed document keeps the text of its earlier rounds.
const EARLIER_ROUNDS: &str = "## Earlier rounds";

/// `deliverables(understanding)`: each Deliverable under the document's `## Deliverables`
/// heading, in order. Its words leave out the "(dropped)" mark, at either end.
pub fn deliverables(understanding: &str) -> Vec<Deliverable> {
    section_lines(understanding)
        .filter_map(deliverable_line)
        .collect()
}

/// `unclear_lines(document)`: each `Unclear: DL<n>: <why>` line, bulleted or not, as its id
/// and its why.
pub fn unclear_lines(document: &str) -> Vec<(DeliverableId, String)> {
    document
        .lines()
        .filter_map(|line| {
            let rest = without_bullet(line).strip_prefix("Unclear:")?;
            let (id, why) = rest.split_once(':')?;
            Some((deliverable_id(id)?, why.trim().to_owned()))
        })
        .collect()
}

/// `shape_faults(understanding)`: one sentence per fault in the Understanding's shape (no
/// Deliverables section, none in it, an id twice, a backticked span in it); none when it holds.
pub fn shape_faults(understanding: &str) -> Vec<String> {
    let mut faults = Vec::new();
    if !understanding
        .lines()
        .any(|line| line.trim() == "## Deliverables")
    {
        faults.push("understanding.md has no `## Deliverables` heading".to_owned());
        return faults;
    }
    // A line that names a Deliverable and is not written as one would be read as no Deliverable,
    // and the trace would never ask for it.
    for line in section_lines(understanding) {
        if deliverable_line(line).is_none()
            && line.trim_start().starts_with(['-', '*'])
            && let Some(id) = ids_in(line).first()
        {
            faults.push(format!(
                "the line of {} is not written `- **{}.** <words>`",
                id.as_str(),
                id.as_str()
            ));
        }
    }
    let held = deliverables(understanding);
    if held.is_empty() {
        faults.push("understanding.md holds no Deliverable under `## Deliverables`".to_owned());
    }
    // One Deliverable has one id: `DL01` would be a second spelling of `DL1`.
    for deliverable in &held {
        let id = deliverable.id.as_str();
        let digits = &id["DL".len()..];
        if digits.len() > 1 && digits.starts_with('0') {
            let plain = digits.trim_start_matches('0');
            let plain = if plain.is_empty() { "0" } else { plain };
            faults.push(format!("{id} has a leading zero: write DL{plain}"));
        }
    }
    let mut seen: Vec<&DeliverableId> = Vec::new();
    let mut twice: Vec<&DeliverableId> = Vec::new();
    for deliverable in &held {
        if seen.contains(&&deliverable.id) {
            if !twice.contains(&&deliverable.id) {
                twice.push(&deliverable.id);
            }
        } else {
            seen.push(&deliverable.id);
        }
    }
    for id in twice {
        faults.push(format!("the Deliverable {} appears twice", id.as_str()));
    }
    // Counted over the whole section: a span may open on one line and close on a later one.
    let backticks: usize = section_lines(understanding)
        .map(|line| line.matches('`').count())
        .sum();
    if backticks >= 2 {
        faults.push(
            "the Deliverables section holds a backticked span: a file name or a command is a how"
                .to_owned(),
        );
    }
    faults
}

/// `trace_faults(deliverables, document, rows)`: one sentence per fault in the trace from
/// `document`'s `rows` to `deliverables`; none when every Deliverable is served or out of scope
/// and every row names Deliverables the Understanding holds.
pub fn trace_faults(deliverables: &[Deliverable], document: &str, rows: RowKind) -> Vec<String> {
    let prefix = match rows {
        RowKind::Objective => 'O',
        RowKind::Scope => 'S',
    };
    let mut faults = Vec::new();
    let mut named: Vec<DeliverableId> = Vec::new();
    // The rows of rounds signed before are history, some from before rows named Deliverables.
    for line in document
        .lines()
        .take_while(|line| line.trim() != EARLIER_ROUNDS)
        .filter(|line| line.trim_start().starts_with('|'))
    {
        let Some(row) = row_id(line, prefix) else {
            continue;
        };
        let ids = ids_in(line);
        if ids.is_empty() {
            faults.push(format!("row {row} names no Deliverable"));
        }
        for id in ids {
            if !deliverables.iter().any(|held| held.id == id) {
                faults.push(format!(
                    "row {row} names {}, which understanding.md does not hold",
                    id.as_str()
                ));
            }
            named.push(id);
        }
    }
    let out_of_scope: Vec<DeliverableId> = document
        .lines()
        .skip_while(|line| line.trim() != "## Out of scope")
        .skip(1)
        .take_while(|line| {
            let line = line.trim_start();
            !(line.starts_with("# ") || line.starts_with("## "))
        })
        .flat_map(ids_in)
        .collect();
    for deliverable in deliverables.iter().filter(|d| !d.dropped) {
        if !named.contains(&deliverable.id) && !out_of_scope.contains(&deliverable.id) {
            faults.push(format!(
                "the Deliverable {} is named in no row and not under `## Out of scope`",
                deliverable.id.as_str()
            ));
        }
    }
    faults
}

/// The `O<n>` or `S<n>` first cell of a table row, as written; none for any other row.
fn row_id(line: &str, prefix: char) -> Option<String> {
    let cell = line.trim_start().strip_prefix('|')?.split('|').next()?;
    let cell = cell.trim().trim_matches(|c| c == '*' || c == '`');
    let digits = cell.strip_prefix(prefix)?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| cell.to_owned())
}

/// Each `DL<n>` token in `line`, in order: not part of a longer word.
fn ids_in(line: &str) -> Vec<DeliverableId> {
    line.split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(deliverable_id)
        .collect()
}

/// `line` without its indent and, when it is a list item, without its bullet.
fn without_bullet(line: &str) -> &str {
    let line = line.trim_start();
    line.strip_prefix(['-', '*', '+'])
        .and_then(|rest| rest.strip_prefix([' ', '\t']))
        .map_or(line, str::trim_start)
}

/// The lines under the `## Deliverables` heading, up to the next heading of level one or two.
fn section_lines(document: &str) -> impl Iterator<Item = &str> {
    document
        .lines()
        .skip_while(|line| line.trim() != "## Deliverables")
        .skip(1)
        .take_while(|line| {
            let line = line.trim_start();
            !(line.starts_with("# ") || line.starts_with("## "))
        })
}

/// A `- **DL<n>.** <words>` line as a Deliverable; any other line is none.
fn deliverable_line(line: &str) -> Option<Deliverable> {
    let rest = line.trim_start().strip_prefix("- **")?;
    let (id, words) = rest.split_once(".**")?;
    let id = deliverable_id(id)?;
    let words = words.trim();
    let (words, dropped) = match words
        .strip_suffix(DROPPED)
        .or_else(|| words.strip_prefix(DROPPED))
    {
        Some(kept) => (kept.trim(), true),
        None => (words, false),
    };
    Some(Deliverable {
        id,
        words: words.to_owned(),
        dropped,
    })
}

/// `DL<n>`, `n` one or more digits, as an id; anything else is none.
fn deliverable_id(text: &str) -> Option<DeliverableId> {
    let text = text.trim();
    let digits = text.strip_prefix("DL")?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| DeliverableId::from(text))
}

#[cfg(test)]
mod tests;
