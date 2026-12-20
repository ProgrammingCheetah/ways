use std::time::{Instant, SystemTime};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

use crate::app::chair::{ReleaseRow, ReleaseVersion};
use crate::cli::chair::build::Control;
use crate::cli::chair::draw::draw;
use crate::cli::chair::keys::Key;
use crate::cli::chair::model::{Chair, Command, Mode};
use crate::cli::chair::support::{chair, start, ways};
use crate::cli::chair::theme::Theme;
use crate::domain::screen::Meaning;

const ID: &str = "01a3185c-5000-7bab-abab-abababababab";

fn row(key: &str, name: &str, standing: &str, current: bool) -> ReleaseRow {
    let out = standing.starts_with("released");
    ReleaseRow {
        key: ReleaseVersion::from(key),
        name: name.to_owned(),
        label: None,
        out,
        active: !out,
        standing: standing.to_owned(),
        folder: Some(format!(".teams/releases/{key}")),
        current,
        unnumbered: false,
        number: None,
    }
}

/// The chair over two released releases and two not out, the first of those current.
fn open() -> (Chair, Instant) {
    let mut chair = chair((100, 30));
    let mut state = ways();
    state.releases = vec![
        row("0.6.4", "0.6.4", "released 2026-12-01", false),
        row("0.6.5", "0.6.5", "released 2026-12-10", false),
        row("0.6.6", "0.6.6 Labels before numbers", "build", true),
        row(ID, "Steadier build", "design due", false),
    ];
    chair.project.state = Some(state);
    let now = start();
    chair.key(Key::Char('V'), now);
    (chair, now)
}

fn screen(chair: &Chair) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).expect("a terminal");
    terminal
        .draw(|frame| draw(chair, frame, start(), SystemTime::now()))
        .expect("drawn");
    terminal.backend().buffer().clone()
}

fn lines(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// The line holding `words`, and the column they start at.
fn find(buffer: &Buffer, words: &str) -> (u16, u16) {
    for (y, line) in (0u16..).zip(lines(buffer)) {
        if let Some(at) = line.find(words) {
            let x = u16::try_from(line[..at].chars().count()).expect("a column");
            return (x, y);
        }
    }
    panic!(
        "{words} is not on the screen:\n{}",
        lines(buffer).join("\n")
    );
}

#[test]
fn v_opens_releases_listing_every_release_in_order() {
    let (chair, _) = open();
    assert_eq!(
        chair.mode,
        Mode::Releases(Some(ReleaseVersion::from("0.6.6"))),
        "it opens on the current release"
    );
    let shown = screen(&chair);
    find(&shown, "Releases");
    let at = |words: &str| find(&shown, words).1;
    let rows = [
        at("0.6.4"),
        at("0.6.5"),
        at("● 0.6.6 Labels before numbers"),
        at("Steadier build"),
    ];
    assert!(rows.windows(2).all(|pair| pair[0] < pair[1]), "{rows:?}");
    find(&shown, "design due");
}

#[test]
fn releases_box_shows_released_ones_dim_with_their_date() {
    let (chair, _) = open();
    let shown = screen(&chair);
    let dim = Theme::new(true).style(Meaning::Dim);
    let dimmed = |words: &str| {
        let cell = &shown[find(&shown, words)];
        match dim.fg {
            Some(colour) => cell.fg == colour,
            None => cell.modifier.contains(Modifier::DIM),
        }
    };
    assert!(dimmed("released 2026-12-01"));
    assert!(dimmed("released 2026-12-10"));
    assert!(!dimmed("design due"));
}

#[test]
fn releases_box_names_the_folder_under_the_cursor() {
    let (mut chair, now) = open();
    find(&screen(&chair), "folder: .teams/releases/0.6.6");
    chair.key(Key::Down, now);
    find(&screen(&chair), &format!("folder: .teams/releases/{ID}"));
    chair.key(Key::Up, now);
    chair.key(Key::Up, now);
    find(&screen(&chair), "folder: .teams/releases/0.6.5");
}

#[test]
fn releases_box_enter_makes_an_active_release_current() {
    let (mut chair, now) = open();
    chair.key(Key::Down, now);
    let commands = chair.key(Key::Enter, now);
    assert_eq!(
        commands,
        [Command::Control(Control::KeepVersion {
            root: ways().root,
            version: ReleaseVersion::from(ID),
            name: "Steadier build".to_owned(),
        })]
    );
    assert_eq!(chair.mode, Mode::Normal);
}

#[test]
fn releases_box_enter_on_a_released_one_changes_nothing() {
    let (mut chair, now) = open();
    chair.key(Key::Up, now);
    let on = chair.mode.clone();
    assert_eq!(chair.key(Key::Enter, now), []);
    assert_eq!(chair.mode, on, "the box stays as it was");
    chair.key(Key::Esc, now);
    assert_eq!(chair.mode, Mode::Normal);
}

#[test]
fn palette_says_releases_pick_the_current_one() {
    let entry = crate::cli::chair::palette::entries()
        .find(|entry| entry.key == "V")
        .expect("V is listed");
    assert_eq!(entry.name, "Releases: pick the current one");
}

/// The chair at its least height, 24 lines, so the box shows 16 rows, over 20 released releases,
/// the current one and `after` not out after it.
fn open_long(after: usize) -> (Chair, Instant, Buffer) {
    let mut chair = chair((100, 24));
    let mut state = ways();
    state.releases = (0..20)
        .map(|at| {
            let key = format!("0.5.{at}");
            row(&key, &key, "released 2026-11-01", false)
        })
        .collect();
    state
        .releases
        .push(row("0.6.6", "0.6.6 Labels before numbers", "build", true));
    state.releases.extend((1..=after).map(|at| {
        row(
            &format!("next-{at}"),
            &format!("Next {at}"),
            "design due",
            false,
        )
    }));
    chair.project.state = Some(state);
    let now = start();
    chair.key(Key::Char('V'), now);
    let shown = screen_of(&chair);
    (chair, now, shown)
}

fn screen_of(chair: &Chair) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).expect("a terminal");
    terminal
        .draw(|frame| draw(chair, frame, start(), SystemTime::now()))
        .expect("drawn");
    terminal.backend().buffer().clone()
}

/// Whether `words` are on the screen.
fn has(buffer: &Buffer, words: &str) -> bool {
    lines(buffer).iter().any(|line| line.contains(words))
}

#[test]
fn releases_box_opens_with_the_current_release_at_the_top() {
    // Seventeen after it: the current one is the first row, and fifteen of those after it show.
    let (mut chair, now, shown) = open_long(17);
    let top = find(&shown, "Releases").1;
    assert_eq!(find(&shown, "● 0.6.6 Labels before numbers").1, top + 1);
    assert!(has(&shown, "↑ 20 more"), "{}", lines(&shown).join("\n"));
    assert!(has(&shown, "↓ 2 more"));
    assert!((1..=15).all(|at| has(&shown, &format!("Next {at} "))));

    // Up shows the one above and moves the rows with it; down again moves only the cursor.
    chair.key(Key::Up, now);
    let shown = screen_of(&chair);
    assert_eq!(find(&shown, "0.5.19").1, top + 1);
    assert!(has(&shown, "↑ 19 more"));
    chair.key(Key::Down, now);
    chair.key(Key::Down, now);
    let shown = screen_of(&chair);
    assert_eq!(find(&shown, "0.5.19").1, top + 1);
    assert_eq!(
        chair.mode,
        Mode::Releases(Some(ReleaseVersion::from("next-1")))
    );

    // Three after it: as high as the list allows, every one of them in sight.
    let (_, _, shown) = open_long(3);
    let top = find(&shown, "Releases").1;
    assert_eq!(find(&shown, "● 0.6.6 Labels before numbers").1, top + 13);
    assert!((1..=3).all(|at| has(&shown, &format!("Next {at} "))));
    let below = lines(&shown)
        .iter()
        .any(|line| line.contains('↓') && line.contains("more"));
    assert!(!below, "{}", lines(&shown).join("\n"));
}
