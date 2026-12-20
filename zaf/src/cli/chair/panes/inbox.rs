//! The Inbox (D5): everything that waits on the Engineer, most blocking first, as the hub's Next
//! for you list has it, and New Release at its end (0.6.6 D33). Enter answers a question, signs
//! an epic (after its undo), runs a release phase due in the phase pane, makes a New Release,
//! takes a broken project to Problems, and leaves ready work no scheduler ticks to the chair's `b`.
//! `R` on a release's phase, Ready to Sign or number line asks its new label (0.6.6 D35).

use ratatui::text::Line;

use super::{Context, Cursor, Effect, Hint, Pane, Title, Tone, View, first_shown, hint, step};
use crate::app::chair::{BookkeeperView, ChairState, InboxItem};
use crate::app::hub::next::NextKind;
use crate::app::spawn::digest::clock;
use crate::cli::chair::keys::Key;
use crate::cli::chair::layout::PaneId;
use crate::cli::chair::text::{fit, width};
use crate::domain::BatchDue;
use crate::domain::screen::Meaning;

/// The Inbox pane.
pub struct Inbox;

/// What Enter on `item` does. Ready work no scheduler ticks is ignored here: the chair takes the
/// Enter as `b`, since starting the build needs the project's state.
pub fn open(item: &InboxItem) -> Effect {
    match item.kind {
        NextKind::Question | NextKind::Door | NextKind::Failed => item
            .number
            .filter(|_| item.answerable())
            .map_or(Effect::Done, Effect::Answer),
        NextKind::Sign => item.number.map_or(Effect::Done, Effect::Sign),
        NextKind::Number => item.release.clone().map_or(Effect::Done, Effect::AskNumber),
        NextKind::NewRelease => Effect::NewRelease,
        // A flagged Deliverable reopens Understanding on it, not the phase due (D20).
        NextKind::Phase if flagged(item).is_some() => {
            match (super::phase::version_of(item), flagged(item)) {
                (Some(version), Some(id)) => Effect::Reopen(version, id),
                _ => Effect::Note(
                    Tone::Failed,
                    "the release this flag is raised on is unknown".to_owned(),
                ),
            }
        }
        NextKind::Phase => super::phase::version_of(item).map_or_else(
            || {
                Effect::Note(
                    Tone::Failed,
                    "the release this phase is due for is unknown".to_owned(),
                )
            },
            Effect::RunPhase,
        ),
        NextKind::Unticked | NextKind::Held => Effect::Ignored,
        NextKind::Broken => Effect::Focus(PaneId::Problems),
    }
}

/// The Deliverable a flag item names: the one its command reopens Understanding on.
pub fn flagged(item: &InboxItem) -> Option<crate::domain::DeliverableId> {
    let (_, id) = item.command.as_deref()?.rsplit_once(" --deliverable ")?;
    let id = id.trim();
    (!id.is_empty() && !id.contains(char::is_whitespace))
        .then(|| crate::domain::DeliverableId::from(id))
}

/// The epic `item` asks the Engineer to sign, for a sign item.
pub fn signs(item: &InboxItem) -> Option<crate::domain::TicketId> {
    item.number.filter(|_| item.kind == NextKind::Sign)
}

/// The selected item of `state`.
pub fn selected<'a>(state: &'a ChairState, cursor: &Cursor) -> Option<&'a InboxItem> {
    state.inbox.get(cursor.inbox)
}

fn row(view: &View<'_>, item: &InboxItem, selected: bool, width_left: usize) -> Line<'static> {
    let marker = view.marker(selected);
    let (symbol, head) = match item.kind {
        NextKind::Question | NextKind::Door | NextKind::Failed => (
            view.paint(
                Meaning::Waiting,
                if item.kind == NextKind::Door {
                    "!"
                } else {
                    "?"
                },
            ),
            item.number
                .map_or_else(String::new, |number| number.to_string()),
        ),
        NextKind::Sign => (
            view.paint(Meaning::Verb, "◆"),
            item.number
                .map_or_else(String::new, |number| format!("sign {number}")),
        ),
        NextKind::Phase | NextKind::Unticked => (view.paint(Meaning::Verb, "▶"), String::new()),
        NextKind::Broken => (view.paint(Meaning::Failed, "✗"), String::new()),
        NextKind::Number => (view.paint(Meaning::Verb, "#"), String::new()),
        NextKind::NewRelease => (view.paint(Meaning::Verb, "+"), String::new()),
        NextKind::Held => (
            view.paint(Meaning::Waiting, "⏸"),
            item.number
                .map_or_else(String::new, |number| format!("held {number}")),
        ),
    };
    let blocks = format!("{:>2}", item.blocks);
    let text = match (&item.question, item.kind) {
        (Some(question), _) => question.headline().to_owned(),
        (None, NextKind::Sign) => item
            .title
            .split_once(": ")
            .map_or(item.title.as_str(), |(_, title)| title)
            .to_owned(),
        (None, _) => item.title.clone(),
    };
    let used = 2 + 2 + width(&head) + usize::from(!head.is_empty()) + blocks.len() + 1;
    let mut spans = vec![marker, View::plain(" "), symbol, View::plain(" ")];
    if !head.is_empty() {
        spans.push(view.paint(Meaning::Noun, head));
        spans.push(View::plain(" "));
    }
    spans.push(view.paint(Meaning::Dim, blocks));
    spans.push(View::plain(" "));
    spans.push(View::plain(fit(&text, width_left.saturating_sub(used))));
    Line::from(spans)
}

/// When the next batch is due, in words: `batch due 14:52`, `a batch is due now`, or that a
/// Bookkeeper is at work. None when nothing is known of a time.
pub fn batch_words(bookkeeper: &BookkeeperView) -> Option<String> {
    if bookkeeper.running {
        return Some("a Bookkeeper is ruling them".to_owned());
    }
    match bookkeeper.due {
        BatchDue::Now => Some("a batch is due now".to_owned()),
        BatchDue::At(at) => Some(format!(
            "next batch due {}",
            clock(at, crate::adapters::clock::utc_offset(at))
        )),
        BatchDue::Nothing => None,
    }
}

/// One row for each question that waits on the Bookkeeper, below what waits on the Engineer:
/// painted dim, never selected, since the Engineer does not answer these (design 0.6.2, D19).
fn bookkeeper_rows(view: &View<'_>, state: &ChairState, cells: usize) -> Vec<Line<'static>> {
    let words = batch_words(&state.bookkeeper).unwrap_or_default();
    state
        .bookkeeper
        .questions
        .iter()
        .map(|question| {
            let head = format!("{}", question.number);
            let tail = format!("Bookkeeper's · {words}");
            let used = 4 + width(&head) + 1 + width(&tail) + 1;
            Line::from(vec![
                View::plain("  "),
                view.paint(Meaning::Dim, "B"),
                View::plain(" "),
                view.paint(Meaning::Noun, head),
                View::plain(" "),
                view.paint(
                    Meaning::Dim,
                    fit(&question.headline, cells.saturating_sub(used)),
                ),
                View::plain(" "),
                view.paint(Meaning::Dim, tail),
            ])
        })
        .collect()
}

/// Why nothing can move, one line for the fact and one for each cause with its way out; none
/// when `stuck.why` gives no cause.
fn stuck_lines(view: &View<'_>, state: &ChairState, cells: usize) -> Vec<Line<'static>> {
    let Some(stuck) = crate::app::status::stuck::why_stuck(&state.stuck_facts()) else {
        return Vec::new();
    };
    let mut lines = vec![Line::from(vec![
        view.paint(Meaning::Failed, crate::app::status::stuck::LINE),
    ])];
    for cause in &stuck.causes {
        let text = format!("{} → {}", cause.what, cause.way_out);
        lines.push(Line::from(vec![
            View::plain("  "),
            view.paint(Meaning::Failed, "✗"),
            View::plain(" "),
            View::plain(fit(&text, cells.saturating_sub(4))),
        ]));
    }
    lines
}

/// The inbox's items and the Bookkeeper's rows, in `rows` lines.
fn items(view: &View<'_>, state: &ChairState, width: u16, rows: u16) -> Vec<Line<'static>> {
    if state.inbox.is_empty() {
        let mut lines = view.empty(vec![Line::from(vec![
            View::plain("  "),
            view.paint(Meaning::Done, "✓"),
            View::plain(" nothing waits on you"),
        ])]);
        lines.extend(bookkeeper_rows(view, state, usize::from(width)));
        lines.truncate(usize::from(rows));
        return lines;
    }
    let selected = view.cursor.inbox.min(state.inbox.len() - 1);
    let first = first_shown(selected, usize::from(rows));
    let mut lines: Vec<Line<'static>> = state
        .inbox
        .iter()
        .enumerate()
        .skip(first)
        .take(usize::from(rows))
        .map(|(at, item)| row(view, item, at == selected, usize::from(width)))
        .collect();
    // The Bookkeeper's questions follow what waits on you, when the last of it is in view.
    if first + lines.len() >= state.inbox.len() {
        lines.extend(bookkeeper_rows(view, state, usize::from(width)));
        lines.truncate(usize::from(rows));
    }
    lines
}

impl Pane for Inbox {
    fn title(&self, view: &View<'_>) -> Title {
        let count = view.state.map_or(0, ChairState::waiting);
        Title {
            text: "Waiting on you".to_owned(),
            after: vec![view.paint(Meaning::Waiting, count.to_string())],
            right: vec![view.paint(Meaning::Dim, "by work held")],
        }
    }

    fn body(&self, view: &View<'_>, width: u16, rows: u16) -> Vec<Line<'static>> {
        let Some(state) = view.state else {
            return vec![view.reading()];
        };
        // Why nothing can move comes first, above every item (design 0.6.5, D15).
        let mut lines = stuck_lines(view, state, usize::from(width));
        let kept = usize::from(rows).saturating_sub(lines.len());
        lines.extend(items(
            view,
            state,
            width,
            u16::try_from(kept).unwrap_or(u16::MAX),
        ));
        lines.truncate(usize::from(rows));
        lines
    }

    fn key(&self, key: Key, context: Context<'_>, cursor: &mut Cursor) -> Effect {
        let Some(state) = context.state else {
            return Effect::Ignored;
        };
        if let Some(next) = step(key, cursor.inbox, state.inbox.len()) {
            cursor.inbox = next;
            cursor.scroll = 0;
            return Effect::Done;
        }
        match key {
            Key::Enter => selected(state, cursor).map_or(Effect::Done, open),
            Key::Char('s') => selected(state, cursor)
                .and_then(signs)
                .map_or(Effect::Ignored, Effect::Sign),
            Key::Char('R') => selected(state, cursor)
                .and_then(|item| item.release.clone())
                .map_or(Effect::Ignored, Effect::Rename),
            _ => Effect::Ignored,
        }
    }

    fn click(&self, row: u16, _column: u16, context: Context<'_>, cursor: &mut Cursor) -> Effect {
        let Some(state) = context.state else {
            return Effect::Done;
        };
        // The lines of why nothing can move sit above the items: a click on them selects nothing.
        let above = crate::app::status::stuck::why_stuck(&state.stuck_facts())
            .map_or(0, |stuck| stuck.causes.len() + 1);
        let rows = usize::from(context.rows.saturating_sub(1)).saturating_sub(above);
        let first = first_shown(cursor.inbox.min(state.inbox.len().saturating_sub(1)), rows);
        let at = first + usize::from(row).saturating_sub(1 + above);
        if usize::from(row) > above && at < state.inbox.len() {
            cursor.inbox = at;
            cursor.scroll = 0;
        }
        Effect::Done
    }

    fn hints(&self, _view: &View<'_>) -> Vec<Hint> {
        vec![
            hint("j/k", "move"),
            hint("Enter", "answer"),
            hint("o", "start phase"),
            hint("Tab", "next pane"),
            hint("q", "quit"),
        ]
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, UNIX_EPOCH};

    use super::*;
    use crate::app::chair::load::Load;
    use crate::cli::chair::panes::Looks;
    use crate::cli::chair::support::ways;
    use crate::cli::chair::theme::Theme;
    use crate::domain::EpicStage;

    fn text(lines: &[Line<'_>]) -> Vec<String> {
        lines
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect()
            })
            .collect()
    }

    fn drawn(state: &ChairState) -> Vec<String> {
        let cursor = Cursor::default();
        let looks = Looks::default();
        let view = View {
            state: Some(state),
            project: "ways",
            theme: Theme::new(false),
            focused: true,
            frame: 0,
            cursor: &cursor,
            answer: None,
            session: None,
            looks: &looks,
            load: &Load::Fresh {
                at: std::time::SystemTime::UNIX_EPOCH,
            },
        };
        text(&Inbox.body(&view, 120, 20))
    }

    #[test]
    fn chair_says_nothing_can_move_and_why() {
        let mut state = ways();
        state.now.running.clear();
        state.now.ready = 0;
        state.now.watch = None;
        let epic = state
            .epics
            .iter_mut()
            .find(|epic| !epic.closed && epic.stage != EpicStage::Done)
            .expect("an open epic");
        epic.hold = Some("planning failed twice".to_owned());
        epic.hold_way_out = Some("fix the cause, then zaf plan again 224".to_owned());
        let lines = drawn(&state);
        assert_eq!(lines[0], crate::app::status::stuck::LINE);
        assert!(
            lines
                .iter()
                .any(|line| line.contains("planning failed twice")
                    && line.contains("fix the cause, then zaf plan again 224")),
            "{lines:?}"
        );
        // Something running: nothing is said.
        state.now.ready = 1;
        assert!(drawn(&state)[0] != crate::app::status::stuck::LINE);
    }

    fn view(due: BatchDue, running: bool) -> BookkeeperView {
        BookkeeperView {
            questions: Vec::new(),
            due,
            running,
            enabled: false,
            failed: false,
        }
    }

    #[test]
    fn a_waiting_question_names_when_the_next_batch_is_due() {
        let at = UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let words = batch_words(&view(BatchDue::At(at), false)).expect("a time");
        assert!(words.starts_with("next batch due "), "{words}");
        assert_eq!(words.len(), "next batch due 00:00".len());
        assert_eq!(
            batch_words(&view(BatchDue::Now, false)).as_deref(),
            Some("a batch is due now")
        );
        assert_eq!(
            batch_words(&view(BatchDue::Nothing, true)).as_deref(),
            Some("a Bookkeeper is ruling them")
        );
        assert_eq!(batch_words(&view(BatchDue::Nothing, false)), None);
    }
}
