//! Draws the chair into a frame: the tab bar and its rule, the panes and their borders, the status
//! line, the key bar and the palette, as the mock lays them out. Only reads the [`Chair`];
//! ratatui's diffing sends the terminal only the cells that changed.

use std::time::{Instant, SystemTime};

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

use super::layout::PaneId;
use super::model::{Chair, MIN_COLUMNS, MIN_ROWS, Mode, Status};
use super::palette;
use super::panes::{Tone, first_shown, pane};
use super::releases;
use super::text::{fit, width};
use crate::app::chair::load::Load;
use crate::app::chair::{ChairState, ReleaseVersion};
use crate::cli::steps::FRAMES;
use crate::domain::screen::Meaning;

/// An age in its largest whole unit: `45s`, `3m`, `5h`, `2d`.
fn age_words(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3600 => format!("{}m", seconds / 60),
        3600..86_400 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86_400),
    }
}

/// The palette's width.
const PALETTE_WIDTH: u16 = 40;
/// The Releases box's width: room for a label of 48 and its date, or an ID's folder.
const RELEASES_WIDTH: u16 = 76;

/// Draws `chair` into `frame` at `now` (`wall` on the clock, for the state's age).
pub fn draw(chair: &Chair, frame: &mut Frame<'_>, now: Instant, wall: SystemTime) {
    let area = frame.area();
    draw_into(chair, frame.buffer_mut(), area, now, wall);
}

/// Draws `chair` into `buffer` over `area`.
pub fn draw_into(chair: &Chair, buffer: &mut Buffer, area: Rect, now: Instant, wall: SystemTime) {
    if !chair.fits() {
        let words = format!(
            " zaf needs at least {MIN_COLUMNS}×{MIN_ROWS}; this terminal is {}×{}.",
            area.width, area.height
        );
        buffer.set_string(
            area.x,
            area.y,
            fit(&words, usize::from(area.width)),
            Style::new(),
        );
        return;
    }
    let state = chair.shown();
    header(chair, buffer, area, state.as_ref());
    let dim = chair.theme.style(Meaning::Dim);
    let panes_area = chair.panes_area();
    for (x, y, glyph) in chair.layout.borders(panes_area) {
        if let Some(cell) = buffer.cell_mut((x, y)) {
            cell.set_char(glyph).set_style(dim);
        }
    }
    for (id, rect) in chair.layout.panes(panes_area) {
        draw_pane(chair, buffer, id, rect, state.as_ref());
    }
    status_line(chair, buffer, area, now, wall);
    key_bar(chair, buffer, area);
    if let Mode::Palette(selected) = chair.mode {
        palette(chair, buffer, area, selected);
    }
    if let Mode::Reopen(selected) = chair.mode {
        reopen_list(chair, buffer, area, selected);
    }
    if let Mode::Releases(on) = &chair.mode
        && let Some(state) = &state
    {
        releases_list(chair, buffer, area, state, on.as_ref());
    }
    question_box(chair, buffer, area);
}

/// Writes `spans` at `(x, y)`, cut at `width` cells.
fn put(buffer: &mut Buffer, x: u16, y: u16, spans: Vec<Span<'static>>, width: u16) {
    buffer.set_line(x, y, &Line::from(spans), width);
}

/// The cells `spans` take.
fn cells(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| width(&span.content)).sum()
}

/// `left`, and `right` flush with the end of `width` when both fit with a space between.
fn joined(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    let (used, more) = (cells(&left), cells(&right));
    if right.is_empty() || used + 1 + more > width {
        return left;
    }
    let mut spans = left;
    spans.push(Span::raw(" ".repeat(width - used - more)));
    spans.extend(right);
    spans
}

/// The title row: the program, the project it was opened on and what waits on the Engineer
/// there. One project, so there is nothing to pick and nothing to click.
fn header(chair: &Chair, buffer: &mut Buffer, area: Rect, state: Option<&ChairState>) {
    let theme = chair.theme;
    let mut left = vec![
        Span::raw(" "),
        Span::styled("zaf", theme.style(Meaning::Program)),
        Span::raw("  "),
        Span::styled(chair.project.name.to_string(), theme.style(Meaning::Noun)),
    ];
    let badge = chair.badge();
    if badge > 0 {
        left.push(Span::raw(" "));
        left.push(Span::styled(
            format!("?{badge}"),
            theme.style(Meaning::Waiting),
        ));
    }
    left.push(Span::raw("   "));
    if let Some(pane) = chair.layout.maximised() {
        left.push(Span::styled(
            format!(" max: {} ", pane.name()),
            theme.reverse(),
        ));
    }
    let spinner = FRAMES[chair.frame % FRAMES.len()];
    let right = match state.and_then(|read| Some((read, read.now.watch.as_ref()?))) {
        // The release it builds as the Engineer reads it (0.6.6 D9).
        Some((read, watch)) if watch.running => vec![
            Span::styled(
                watch
                    .version
                    .as_ref()
                    .map_or_else(|| "?".to_owned(), |key| read.release_name(key)),
                theme.style(Meaning::Noun),
            ),
            Span::raw(" "),
            Span::styled(spinner, theme.style(Meaning::Verb)),
            Span::raw(" building "),
            Span::styled("·", theme.style(Meaning::Dim)),
            Span::raw(format!(" {} running ", read.now.running.len())),
        ],
        _ if state.is_none() => vec![Span::styled("reading… ", theme.style(Meaning::Dim))],
        _ => vec![Span::styled("nothing building ", theme.style(Meaning::Dim))],
    };
    put(
        buffer,
        area.x,
        area.y,
        joined(left, right, usize::from(area.width)),
        area.width,
    );
}

fn draw_pane(
    chair: &Chair,
    buffer: &mut Buffer,
    id: PaneId,
    rect: Rect,
    state: Option<&ChairState>,
) {
    let view = chair.view(state, id);
    let theme = chair.theme;
    let pane = pane(id);
    let title = pane.title(&view);
    let mut left = if view.focused {
        vec![
            Span::styled("▌ ", theme.style(Meaning::Verb)),
            Span::styled(title.text, theme.style(Meaning::Verb)),
        ]
    } else {
        vec![Span::raw("  "), Span::styled(title.text, theme.bold())]
    };
    if !title.after.is_empty() {
        left.push(Span::raw(" "));
        left.extend(title.after);
    }
    let mut right = title.right;
    if !right.is_empty() {
        right.push(Span::raw(" "));
    }
    put(
        buffer,
        rect.x,
        rect.y,
        joined(left, right, usize::from(rect.width)),
        rect.width,
    );
    let rows = rect.height.saturating_sub(1);
    let body = Rect {
        y: rect.y + 1,
        height: rows,
        ..rect
    };
    if pane.draw_body(&view, body, buffer) {
        return;
    }
    for (offset, line) in pane
        .body(&view, rect.width, rows)
        .into_iter()
        .take(usize::from(rows))
        .enumerate()
    {
        let y = rect.y + 1 + u16::try_from(offset).unwrap_or(0);
        buffer.set_line(rect.x, y, &line, rect.width);
    }
}

/// `spans` cut to `width` cells, the last one kept ended with `…` when any was cut.
fn cut(spans: Vec<Span<'static>>, width: usize) -> Vec<Span<'static>> {
    if cells(&spans) <= width {
        return spans;
    }
    let mut kept = Vec::new();
    let mut used = 0;
    for span in spans {
        let size = super::text::width(&span.content);
        if used + size < width {
            used += size;
            kept.push(span);
            continue;
        }
        let content = fit(&span.content, width - used);
        kept.push(Span::styled(content, span.style));
        break;
    }
    kept
}

fn status_line(chair: &Chair, buffer: &mut Buffer, area: Rect, now: Instant, wall: SystemTime) {
    let theme = chair.theme;
    let y = area.bottom().saturating_sub(2);
    let paint = |meaning: Meaning, text: &str| Span::styled(text.to_owned(), theme.style(meaning));
    let tab = &chair.project;
    // The age of what is shown, and the spinner while a read runs: both when both are true.
    let mut right = Vec::new();
    if tab.reading.is_some() {
        right.push(paint(Meaning::Verb, FRAMES[chair.frame % FRAMES.len()]));
        right.push(Span::raw(" "));
    }
    // A read that failed says why, ahead of the age of what is still shown.
    if let Load::Failed { why, .. } = &tab.load {
        let said = super::text::fit(&format!("could not load: {why}"), 60);
        right.push(paint(Meaning::Failed, &format!("{said} ")));
    }
    match &tab.state {
        // The screen an earlier run left: its age shows until the first read replaces it.
        Some(_) if matches!(tab.load, Load::LastKnown { .. }) => {
            let Load::LastKnown { at } = tab.load else {
                unreachable!("matched above");
            };
            let seconds = wall.duration_since(at).map_or(0, |age| age.as_secs());
            right.push(paint(
                Meaning::Dim,
                &format!("last known, {} old ", age_words(seconds)),
            ));
        }
        Some(state) => {
            let seconds = wall
                .duration_since(state.gathered_at)
                .map_or(0, |age| age.as_secs());
            right.push(paint(Meaning::Dim, &format!("read {seconds}s ago ")));
        }
        None if tab.reading.is_some() => right.push(paint(Meaning::Dim, "reading ")),
        None => {}
    }
    // The state's age always shows; what is said gives way.
    let room = usize::from(area.width).saturating_sub(cells(&right) + 1);
    let mut left = vec![Span::raw(" ")];
    match chair.status(now) {
        Status::Pending {
            words,
            left: seconds,
            more,
        } => {
            left.extend([
                paint(Meaning::Done, "✓"),
                Span::raw(format!(" {words} ")),
                paint(Meaning::Dim, "·"),
                Span::raw(" "),
                paint(Meaning::Verb, "u"),
                Span::raw(" to undo "),
                paint(Meaning::Dim, &format!("({seconds}s)")),
            ]);
            if more > 0 {
                left.push(paint(Meaning::Dim, &format!(" · {more} more wait")));
            }
        }
        Status::Note(note) => {
            let symbol = match note.tone {
                Tone::Done => Some(paint(Meaning::Done, "✓ ")),
                Tone::Failed => Some(paint(Meaning::Failed, "✗ ")),
                Tone::Undone => Some(Span::raw("↶ ")),
                Tone::Plain => None,
            };
            left.extend(symbol);
            left.push(if note.tone == Tone::Plain {
                paint(Meaning::Dim, &note.words)
            } else {
                Span::raw(note.words.clone())
            });
        }
        Status::Ask(ask) => left.extend(super::build::spans(ask, theme)),
        Status::Idle => {
            let reminders = vec![
                vec![paint(Meaning::Dim, "Closing zaf never stops the build")],
                vec![paint(Meaning::Verb, ":"), paint(Meaning::Dim, " actions")],
                vec![paint(Meaning::Verb, "^w"), paint(Meaning::Dim, " windows")],
            ];
            for (index, reminder) in reminders.into_iter().enumerate() {
                let mut next = left.clone();
                if index > 0 {
                    next.push(paint(Meaning::Dim, " · "));
                }
                next.extend(reminder);
                if cells(&next) > room {
                    break;
                }
                left = next;
            }
        }
    }
    put(
        buffer,
        area.x,
        y,
        joined(cut(left, room), right, usize::from(area.width)),
        area.width,
    );
}

fn key_bar(chair: &Chair, buffer: &mut Buffer, area: Rect) {
    let theme = chair.theme;
    let mut spans = vec![Span::raw(" ")];
    for hint in chair.hints() {
        spans.push(Span::styled(hint.key, theme.style(Meaning::Verb)));
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.what, theme.style(Meaning::Dim)));
        spans.push(Span::raw("  "));
    }
    put(
        buffer,
        area.x,
        area.bottom().saturating_sub(1),
        spans,
        area.width,
    );
}

/// A border row of the palette, [`PALETTE_WIDTH`] wide: `left`, a dash, `label`, a rule, `aside`,
/// a dash, `right`.
fn rule(
    corners: (char, char),
    label: Option<Span<'static>>,
    aside: Option<Span<'static>>,
    style: Style,
) -> Vec<Span<'static>> {
    rule_of(PALETTE_WIDTH, corners, label, aside, style)
}

/// [`rule`] for a box `total` cells wide.
fn rule_of(
    total: u16,
    corners: (char, char),
    label: Option<Span<'static>>,
    aside: Option<Span<'static>>,
    style: Style,
) -> Vec<Span<'static>> {
    let words = label
        .iter()
        .chain(aside.iter())
        .map(|span| width(&span.content));
    let fill = usize::from(total).saturating_sub(4 + words.sum::<usize>());
    let mut spans = vec![Span::styled(format!("{}─", corners.0), style)];
    spans.extend(label);
    spans.push(Span::styled("─".repeat(fill), style));
    spans.extend(aside);
    spans.push(Span::styled(format!("─{}", corners.1), style));
    spans
}

/// The palette: a box over the panes listing every action, scrolled so the selected one shows,
/// with how many more are above or below on its borders.
fn palette(chair: &Chair, buffer: &mut Buffer, area: Rect, selected: usize) {
    let theme = chair.theme;
    let verb = theme.style(Meaning::Verb);
    let dim = theme.style(Meaning::Dim);
    let x = area.x + area.width.saturating_sub(PALETTE_WIDTH) / 2;
    let y = area.y + 4;
    let count = palette::len();
    // The entries reach down to the row above the bottom border, which sits above the status line.
    let room = usize::from(area.bottom().saturating_sub(4).saturating_sub(y)).max(1);
    let shown = count.min(room);
    let first = first_shown(selected, shown);
    let more = |arrow: &str, many: usize| {
        (many > 0).then(|| Span::styled(format!(" {arrow} {many} more "), dim))
    };
    let heading = Some(Span::styled(" actions ", theme.bold()));
    put(
        buffer,
        x,
        y,
        rule(('┌', '┐'), heading, more("↑", first), verb),
        PALETTE_WIDTH,
    );
    for (row, (index, entry)) in palette::entries()
        .enumerate()
        .skip(first)
        .take(shown)
        .enumerate()
    {
        let text = format!(" {:<30} {:>5} ", fit(entry.name, 30), entry.key);
        let style = if index == selected {
            theme.reverse()
        } else {
            Style::new()
        };
        put(
            buffer,
            x,
            y + 1 + u16::try_from(row).unwrap_or(0),
            vec![
                Span::styled("│", verb),
                Span::styled(text, style),
                Span::styled("│", verb),
            ],
            PALETTE_WIDTH,
        );
    }
    put(
        buffer,
        x,
        y + 1 + u16::try_from(shown).unwrap_or(0),
        rule(('└', '┘'), None, more("↓", count - first - shown), verb),
        PALETTE_WIDTH,
    );
}

/// The Deliverables the palette's reopen entry lists, flagged ones first and marked `!`, in a box
/// like the palette's; while they are read, or when they cannot be, a line that says so.
fn reopen_list(chair: &Chair, buffer: &mut Buffer, area: Rect, selected: usize) {
    let theme = chair.theme;
    let verb = theme.style(Meaning::Verb);
    let x = area.x + area.width.saturating_sub(PALETTE_WIDTH) / 2;
    let y = area.y + 4;
    let lines: Vec<(String, bool)> = match chair.looks.deliverables.as_ref().map(|read| &read.picks)
    {
        None => vec![("reading the Deliverables…".to_owned(), false)],
        Some(Err(why)) => vec![(why.clone(), false)],
        Some(Ok(picks)) if picks.is_empty() => {
            vec![("understanding.md holds no Deliverable".to_owned(), false)]
        }
        Some(Ok(picks)) => picks
            .iter()
            .enumerate()
            .map(|(index, pick)| {
                let mark = if pick.flag.is_some() { '!' } else { ' ' };
                (
                    format!("{mark} {} {}", pick.id, pick.words),
                    index == selected,
                )
            })
            .collect(),
    };
    let room = usize::from(area.bottom().saturating_sub(4).saturating_sub(y)).max(1);
    let shown = lines.len().min(room);
    let first = first_shown(selected, shown);
    let heading = Some(Span::styled(" reopen Understanding on ", theme.bold()));
    put(
        buffer,
        x,
        y,
        rule(('┌', '┐'), heading, None, verb),
        PALETTE_WIDTH,
    );
    for (row, (text, picked)) in lines.iter().skip(first).take(shown).enumerate() {
        let inner = usize::from(PALETTE_WIDTH).saturating_sub(4);
        let style = if *picked {
            theme.reverse()
        } else {
            Style::new()
        };
        put(
            buffer,
            x,
            y + 1 + u16::try_from(row).unwrap_or(0),
            vec![
                Span::styled("│", verb),
                Span::styled(format!(" {:<inner$} ", fit(text, inner)), style),
                Span::styled("│", verb),
            ],
            PALETTE_WIDTH,
        );
    }
    put(
        buffer,
        x,
        y + 1 + u16::try_from(shown).unwrap_or(0),
        rule(('└', '┘'), None, None, verb),
        PALETTE_WIDTH,
    );
}

/// The Releases box (0.6.6 design D15): a row per release, the current one marked `●` and the
/// released ones dim, and at its foot the folder of the one under the cursor.
fn releases_list(
    chair: &Chair,
    buffer: &mut Buffer,
    area: Rect,
    state: &ChairState,
    on: Option<&ReleaseVersion>,
) {
    let theme = chair.theme;
    let verb = theme.style(Meaning::Verb);
    let dim = theme.style(Meaning::Dim);
    let total = RELEASES_WIDTH.min(area.width);
    let inner = usize::from(total).saturating_sub(4);
    let x = area.x + area.width.saturating_sub(total) / 2;
    let y = area.y + 2;
    let at = releases::selected(state, on);
    // Below the rows: the folder and the bottom border, above the status line and the key bar.
    let room = usize::from(area.bottom().saturating_sub(4).saturating_sub(y + 2)).max(1);
    let shown = state.releases.len().min(room);
    let first = releases::first_row(state, chair.releases_top.as_ref(), at, shown);
    let more = |arrow: &str, many: usize| {
        (many > 0).then(|| Span::styled(format!(" {arrow} {many} more "), dim))
    };
    let line = |text: String, style: Style| {
        let gap = inner.saturating_sub(width(&text));
        vec![
            Span::styled("│", verb),
            Span::styled(format!(" {text}{} ", " ".repeat(gap)), style),
            Span::styled("│", verb),
        ]
    };
    let heading = Some(Span::styled(" Releases ", theme.bold()));
    let top = rule_of(total, ('┌', '┐'), heading, more("↑", first), verb);
    let mut rows = vec![top];
    let listed = state.releases.iter().enumerate().skip(first).take(shown);
    rows.extend(listed.map(|(index, row)| {
        let mark = if row.current { '●' } else { ' ' };
        let room = inner.saturating_sub(width(&row.standing) + 4);
        let name = fit(&row.name, room);
        let pad = " ".repeat(room.saturating_sub(width(&name)));
        let mut style = if row.out { dim } else { Style::new() };
        if index == at {
            style = style.patch(theme.reverse());
        }
        line(format!("{mark} {name}{pad}  {}", row.standing), style)
    }));
    if state.releases.is_empty() {
        rows.push(line("no release yet".to_owned(), Style::new()));
    }
    let folder = state.releases.get(at).map_or_else(String::new, |row| {
        row.folder.as_ref().map_or_else(
            || "no release folder".to_owned(),
            |folder| format!("folder: {folder}"),
        )
    });
    rows.push(line(fit(&folder, inner), dim));
    let below = state.releases.len().saturating_sub(first + shown);
    rows.push(rule_of(total, ('└', '┘'), None, more("↓", below), verb));
    let height = u16::try_from(rows.len()).unwrap_or(u16::MAX);
    clear(buffer, Rect::new(x, y, total, height).intersection(area));
    for (row, spans) in (y..area.bottom()).zip(rows) {
        put(buffer, x, row, spans, total);
    }
}

/// The question box (D45): the question shown, centred over every pane, its title on the top
/// border with "n of m" when more wait, its lines and then the words of each key that answers it.
fn question_box(chair: &Chair, buffer: &mut Buffer, area: Rect) {
    let Some((question, at, total)) = chair.questions.shown() else {
        return;
    };
    let theme = chair.theme;
    let verb = theme.style(Meaning::Verb);
    let mut rows: Vec<Vec<Span<'static>>> = question
        .lines
        .iter()
        .map(|line| {
            line.iter()
                .map(|(meaning, text)| Span::styled(text.to_string(), theme.style(*meaning)))
                .collect()
        })
        .collect();
    rows.push(Vec::new());
    rows.extend(
        question
            .keys
            .iter()
            .map(|answer| vec![Span::raw(answer.words.to_string())]),
    );
    let widest = rows.iter().map(|row| cells(row)).max().unwrap_or(0);
    let title = format!(" {} ", question.title);
    let count = (total > 1).then(|| format!(" {at} of {total} "));
    let heading = width(&title) + count.as_ref().map_or(0, |words| width(words));
    let wanted = widest.max(heading + 2).max(30) + 2;
    let room = usize::from(area.width).saturating_sub(2).max(4);
    let inside = wanted.min(room - 2);
    let total_width = u16::try_from(inside + 2).unwrap_or(u16::MAX);
    let height = u16::try_from(rows.len() + 2)
        .unwrap_or(u16::MAX)
        .min(area.height);
    let x = area.x + area.width.saturating_sub(total_width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    let fill = inside.saturating_sub(heading + 1);
    let mut top = vec![
        Span::styled("┌─", verb),
        Span::styled(fit(&title, inside.saturating_sub(1)), theme.bold()),
        Span::styled("─".repeat(fill), verb),
    ];
    if let Some(words) = count {
        top.push(Span::styled(words, theme.style(Meaning::Dim)));
    }
    top.push(Span::styled("┐", verb));
    clear(buffer, Rect::new(x, y, total_width, height));
    put(buffer, x, y, top, total_width);
    for (row, spans) in rows.into_iter().enumerate() {
        let row_y = y + 1 + u16::try_from(row).unwrap_or(0);
        if row_y + 1 >= y + height {
            break;
        }
        let gap = inside.saturating_sub(1 + cells(&spans));
        let mut line = vec![Span::styled("│", verb), Span::raw(" ")];
        line.extend(cut(spans, inside.saturating_sub(1)));
        line.push(Span::raw(" ".repeat(gap)));
        line.push(Span::styled("│", verb));
        put(buffer, x, row_y, line, total_width);
    }
    let bottom = format!("└{}┘", "─".repeat(inside));
    put(
        buffer,
        x,
        y + height - 1,
        vec![Span::styled(bottom, verb)],
        total_width,
    );
}

/// Blanks `rect`, so what is under the box does not show through.
fn clear(buffer: &mut Buffer, rect: Rect) {
    for y in rect.top()..rect.bottom() {
        for x in rect.left()..rect.right() {
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.reset();
            }
        }
    }
}

#[cfg(test)]
mod tests;
