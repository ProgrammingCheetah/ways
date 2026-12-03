//! The answer set (design 0.6.2, D6 and I4): the Bookkeeper's TOML on stdin, one `[[entry]]` per
//! question, each a ruling or an escalation. It is model-written text that becomes rulings, so it
//! is parsed here, once, and nothing deeper reads the TOML.

use toml::{Table, Value};

use super::answer_check::{AnswerRefusal, RefusalText};
use crate::domain::{
    EscalationReason, Quote, Replan, RulingSource, RulingText, ScopeLine, TicketId,
    holds_a_zaf_line,
};

/// An answer set, parsed: its entries in the order they were written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnswerSet {
    /// The entries, one per question.
    pub entries: Vec<AnswerEntry>,
}

/// One entry of an answer set: it rules its question or escalates it, never both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerEntry {
    /// A ruling (`rule`).
    Rule {
        /// The question it rules.
        question: TicketId,
        /// The ruling's text.
        text: RulingText,
        /// The earlier rulings and pages it goes by (`per`).
        per: Vec<RulingSource>,
        /// The ruled door it goes by, which a door question needs (D7, check 5).
        precedent: Option<Precedent>,
        /// The questions its answer depends on.
        rests_on: Vec<TicketId>,
        /// The re-plan it asks for (D18).
        replan: Option<Replan>,
    },
    /// An escalation to the Engineer (`escalate`).
    Escalate {
        /// The question it escalates.
        question: TicketId,
        /// Why (`escalate`).
        reason: EscalationReason,
        /// The answer the Bookkeeper would give (`recommend`).
        recommended: RulingText,
        /// The questions its answer depends on.
        rests_on: Vec<TicketId>,
    },
}

/// The earlier ruling on a door question that a ruling on a door goes by (D7, check 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Precedent {
    /// The ruled door question.
    pub question: TicketId,
    /// The words of its ruling the new ruling rests on, found there word for word.
    pub quote: Quote,
}

/// The fields either kind of entry may carry.
const COMMON: [&str; 2] = ["question", "rests_on"];
/// The fields only a ruling carries.
const RULING: [&str; 4] = ["rule", "per", "precedent", "replan"];
/// The fields only an escalation carries.
const ESCALATION: [&str; 2] = ["escalate", "recommend"];

/// Parses an answer set from its TOML, refusing the shapes D6 refuses: an entry that both rules
/// and escalates, a field it does not know, a line break in a one-line field, an empty text, and
/// any text holding a line that opens `<!-- zaf:`. Every refusal is returned, not the first, each
/// naming its entry's question when the entry names one.
///
/// A set that is not TOML, or that holds no entry, is refused whole: it fails closed.
pub fn parse(text: &str) -> Result<AnswerSet, Vec<AnswerRefusal>> {
    let table: Table = match text.parse() {
        Ok(table) => table,
        Err(error) => {
            let error: toml::de::Error = error;
            let message = error.message().replace(['\n', '\r'], " ");
            return Err(vec![whole(format!("the set is not TOML: {message}"))]);
        }
    };
    let mut refusals: Vec<AnswerRefusal> = table
        .keys()
        .filter(|key| key.as_str() != "entry")
        .map(|key| whole(format!("an unknown field `{key}`")))
        .collect();
    let items: &[Value] = match table.get("entry") {
        Some(Value::Array(items)) => items,
        Some(_) => {
            refusals.push(whole(
                "`entry` is not a list of [[entry]] tables".to_owned(),
            ));
            &[]
        }
        None => &[],
    };
    if items.is_empty() && table.get("entry").is_none_or(Value::is_array) {
        refusals.push(whole("the set holds no [[entry]]".to_owned()));
    }
    let mut entries = Vec::new();
    for (index, item) in items.iter().enumerate() {
        match entry(index + 1, item) {
            Ok(parsed) => entries.push(parsed),
            Err(mut refused) => refusals.append(&mut refused),
        }
    }
    if refusals.is_empty() {
        Ok(AnswerSet { entries })
    } else {
        Err(refusals)
    }
}

/// A refusal of the set as a whole, naming no question.
fn whole(why: String) -> AnswerRefusal {
    AnswerRefusal {
        question: None,
        why: RefusalText::from(why),
    }
}

/// Parses the `position`th entry (from 1), or every refusal of it.
fn entry(position: usize, item: &Value) -> Result<AnswerEntry, Vec<AnswerRefusal>> {
    let Some(table) = item.as_table() else {
        return Err(vec![whole(format!("entry {position} is not a table"))]);
    };
    let mut reader = EntryReader::new(position, table);
    reader.unknown_fields();
    let rests_on = reader.tickets("rests_on");
    let rule = reader.text("rule", Shape::Lines);
    let escalate = reader.text("escalate", Shape::OneLine);
    let recommend = reader.text("recommend", Shape::OneLine);
    let per = reader.sources("per");
    let precedent = reader.precedent();
    let replan = reader.replan();
    let built = match (reader.has("rule"), reader.has("escalate")) {
        (true, true) => {
            reader.refuse("both rules and escalates".to_owned());
            None
        }
        (false, false) => {
            reader.refuse("neither rules nor escalates".to_owned());
            None
        }
        (true, false) => {
            reader.foreign(&ESCALATION, "a ruling");
            match (reader.question, rule, precedent, replan) {
                (Some(question), Some(text), Some(precedent), Some(replan)) => {
                    Some(AnswerEntry::Rule {
                        question,
                        text: RulingText::from(text),
                        per,
                        precedent,
                        rests_on,
                        replan,
                    })
                }
                _ => None,
            }
        }
        (false, true) => {
            reader.foreign(&RULING, "an escalation");
            if !reader.has("recommend") {
                reader.refuse("escalates with no `recommend`".to_owned());
            }
            match (reader.question, escalate, recommend) {
                (Some(question), Some(reason), Some(recommended)) => Some(AnswerEntry::Escalate {
                    question,
                    reason: EscalationReason::from(reason),
                    recommended: RulingText::from(recommended),
                    rests_on,
                }),
                _ => None,
            }
        }
    };
    match built {
        Some(parsed) if reader.refusals.is_empty() => Ok(parsed),
        _ => Err(reader.refusals),
    }
}

/// How a text may be laid out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// One line: a line break is refused.
    OneLine,
    /// Any number of lines.
    Lines,
}

/// Reads one entry's fields, collecting every refusal under the entry's question.
struct EntryReader<'a> {
    /// The entry's place in the set, from 1, named while its question is not known.
    position: usize,
    /// The entry's fields.
    table: &'a Table,
    /// Its question, once read.
    question: Option<TicketId>,
    /// What was refused so far.
    refusals: Vec<AnswerRefusal>,
}

impl<'a> EntryReader<'a> {
    /// A reader of `table`, the `position`th entry, with its question read first so every later
    /// refusal can name it.
    fn new(position: usize, table: &'a Table) -> Self {
        let mut reader = Self {
            position,
            table,
            question: None,
            refusals: Vec::new(),
        };
        match table.get("question") {
            None => reader.refuse("names no `question`".to_owned()),
            Some(value) => reader.question = reader.ticket("question", value),
        }
        reader
    }

    /// Refuses the entry for `why`, naming its question, or its place when the question is not
    /// known.
    fn refuse(&mut self, why: String) {
        let why = match self.question {
            Some(_) => why,
            None => format!("entry {}: {why}", self.position),
        };
        self.refusals.push(AnswerRefusal {
            question: self.question,
            why: RefusalText::from(why),
        });
    }

    /// Whether the entry carries `key`.
    fn has(&self, key: &str) -> bool {
        self.table.contains_key(key)
    }

    /// Refuses every field no entry knows.
    fn unknown_fields(&mut self) {
        let unknown: Vec<String> = self
            .table
            .keys()
            .filter(|key| {
                let key = key.as_str();
                !(COMMON.contains(&key) || RULING.contains(&key) || ESCALATION.contains(&key))
            })
            .cloned()
            .collect();
        for key in unknown {
            self.refuse(format!("an unknown field `{key}`"));
        }
    }

    /// Refuses each of `fields` the entry carries, as no field of `kind`.
    fn foreign(&mut self, fields: &[&str], kind: &str) {
        for field in fields {
            if self.has(field) {
                self.refuse(format!("`{field}` is not a field of {kind}"));
            }
        }
    }

    /// `value`, the field `name`, as a ticket number, or none and refused.
    fn ticket(&mut self, name: &str, value: &Value) -> Option<TicketId> {
        match value.as_integer().and_then(|n| u64::try_from(n).ok()) {
            Some(number) if number > 0 => Some(TicketId::from(number)),
            _ => {
                self.refuse(format!("`{name}` is not a ticket number"));
                None
            }
        }
    }

    /// The list of ticket numbers under `key`, empty when absent; what is not one is refused.
    fn tickets(&mut self, key: &str) -> Vec<TicketId> {
        let Some(value) = self.table.get(key) else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.refuse(format!("`{key}` is not a list of ticket numbers"));
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| self.ticket(key, item))
            .collect()
    }

    /// The text under `key`, if the entry carries it as one; refused when it is not a string, is
    /// empty, breaks `shape` or holds a `<!-- zaf:` line.
    fn text(&mut self, key: &str, shape: Shape) -> Option<String> {
        let value = self.table.get(key)?;
        self.text_of(key, value, shape, true)
    }

    /// `value`, the field `name`, as a text; refused when it is not a string, breaks `shape`,
    /// holds a `<!-- zaf:` line, or is empty when `filled` is required.
    fn text_of(&mut self, name: &str, value: &Value, shape: Shape, filled: bool) -> Option<String> {
        let Some(text) = value.as_str() else {
            self.refuse(format!("`{name}` is not a string"));
            return None;
        };
        let refused_before = self.refusals.len();
        if filled && text.trim().is_empty() {
            self.refuse(format!("`{name}` is empty"));
        }
        if shape == Shape::OneLine && text.contains(['\n', '\r']) {
            self.refuse(format!("`{name}` holds a line break"));
        }
        if holds_a_zaf_line(text) {
            self.refuse(format!("`{name}` holds a `<!-- zaf:` line"));
        }
        (self.refusals.len() == refused_before).then(|| text.to_owned())
    }

    /// The `per` list, empty when absent; each item one line with no `<!-- zaf:` line.
    fn sources(&mut self, key: &str) -> Vec<RulingSource> {
        let Some(value) = self.table.get(key) else {
            return Vec::new();
        };
        let Some(items) = value.as_array() else {
            self.refuse(format!("`{key}` is not a list of strings"));
            return Vec::new();
        };
        items
            .iter()
            .filter_map(|item| self.text_of(key, item, Shape::OneLine, false))
            .map(RulingSource::from)
            .collect()
    }

    /// The inline table under `key` with exactly `fields`, or none and refused; absent is
    /// `Some(None)`.
    fn table_of(&mut self, key: &str, fields: [&str; 2]) -> Option<Option<&'a Table>> {
        let Some(value) = self.table.get(key) else {
            return Some(None);
        };
        let Some(table) = value.as_table() else {
            self.refuse(format!("`{key}` is not a table"));
            return None;
        };
        let mut whole = true;
        for field in table
            .keys()
            .filter(|field| !fields.contains(&field.as_str()))
        {
            self.refuse(format!("an unknown field `{key}.{field}`"));
            whole = false;
        }
        for field in fields.iter().filter(|field| !table.contains_key(**field)) {
            self.refuse(format!("`{key}` names no `{field}`"));
            whole = false;
        }
        whole.then_some(Some(table))
    }

    /// The `precedent`: `Some(None)` when absent, `None` when refused.
    fn precedent(&mut self) -> Option<Option<Precedent>> {
        let Some(table) = self.table_of("precedent", ["question", "quote"])? else {
            return Some(None);
        };
        let question = self.ticket("precedent.question", &table["question"]);
        let quote = self.text_of("precedent.quote", &table["quote"], Shape::OneLine, true);
        Some(Some(Precedent {
            question: question?,
            quote: Quote::from(quote?.as_str()),
        }))
    }

    /// The `replan`: `Some(None)` when absent, `None` when refused.
    fn replan(&mut self) -> Option<Option<Replan>> {
        let Some(table) = self.table_of("replan", ["epic", "scope"])? else {
            return Some(None);
        };
        let epic = self.ticket("replan.epic", &table["epic"]);
        // A scope must say something: an empty one is filed as `Re-plan scope: `, which every
        // board reads back as no re-plan (D18).
        let scope = self.text_of("replan.scope", &table["scope"], Shape::OneLine, true);
        Some(Some(Replan {
            epic: epic?,
            scope: ScopeLine::from(scope?),
        }))
    }
}

#[cfg(test)]
mod tests;
