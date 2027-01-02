//! The four areas, the resize message, the focus mark, and the status bar (FR-003, FR-004,
//! FR-007, FR-051, FR-054, FR-105).

mod support;

use apiman_tui::app::{AppState, Focus};
use apiman_tui::input::Input;
use apiman_tui::preferences::Preferences;
use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::style::Modifier;
use support::Screen;

fn key(code: KeyCode) -> Input {
    Input::Key(code, KeyModifiers::NONE)
}

fn blank_state() -> AppState {
    AppState::new(Preferences::default())
}

/// The cell at the first occurrence of a word.
fn cell_of(screen: &Screen, word: &str) -> (u16, u16) {
    let buffer = screen.buffer();
    let area = buffer.area;
    for y in 0..area.height {
        let row: String = (0..area.width)
            .map(|x| buffer[(x, y)].symbol().to_owned())
            .collect();
        if let Some(index) = row.find(word) {
            let column = row[..index].chars().count();
            return (column as u16, y);
        }
    }
    panic!("{word} not on the screen");
}

#[test]
fn the_four_areas_show_at_80_by_24() {
    let mut screen = Screen::blank(80, 24);
    screen.drive(Vec::new());
    let text = screen.text();
    for title in [" Collection ", " Request ", " Response "] {
        assert!(text.contains(title), "{title} missing:\n{text}");
    }
    assert!(text.contains("No collection"), "{text}");
    assert_eq!(screen.buffer().area.height, 24);
}

#[test]
fn a_screen_below_60_columns_shows_only_the_resize_message() {
    let mut screen = Screen::blank(59, 24);
    screen.drive(Vec::new());
    let text = screen.text();
    assert!(text.contains("too small"), "{text}");
    assert!(!text.contains(" Collection "), "{text}");
    // The way to the help stays in the second last row (feature 006, FR-081).
    let rows: Vec<&str> = text.lines().collect();
    assert!(rows[22].ends_with(" F1  Help "), "{text}");
    assert!(
        rows[2..22].iter().all(|row| row.trim().is_empty()),
        "{text}"
    );
}

#[test]
fn the_layout_returns_after_the_terminal_grows() {
    let mut screen = Screen::blank(59, 24);
    screen.drive(Vec::new());
    screen.terminal.backend_mut().inner.resize(80, 24);
    screen.drive(vec![Input::Resize]);
    assert!(screen.text().contains(" Collection "));
    assert!(!screen.text().contains("too small"));
}

#[test]
fn the_focused_panel_has_a_double_border_and_a_bold_title() {
    let mut screen = Screen::blank(80, 24);
    screen.drive(Vec::new());
    // The tree has the focus at the start.
    let tree = cell_of(&screen, "Collection");
    assert!(screen.buffer()[tree].modifier.contains(Modifier::BOLD));
    assert_eq!(screen.buffer()[(0, 0)].symbol(), "╔");

    screen.drive(vec![key(KeyCode::Tab)]);
    assert_eq!(screen.state.focus, Focus::Editor);
    let request = cell_of(&screen, "Request");
    assert!(screen.buffer()[request].modifier.contains(Modifier::BOLD));
    let other = cell_of(&screen, "Collection");
    assert!(!screen.buffer()[other].modifier.contains(Modifier::BOLD));
}

#[test]
fn the_tls_warning_and_the_focus_work_without_color() {
    let mut state = blank_state();
    state.tls_check_off = true;
    let mut screen = Screen::new(80, 24, state);
    screen.theme.color = false;
    screen.drive(Vec::new());
    let warning = cell_of(&screen, "TLS CHECK OFF");
    assert!(screen.buffer()[warning].modifier.contains(Modifier::BOLD));
    // The focus is still visible without color: the double border is text.
    assert_eq!(screen.buffer()[(0, 0)].symbol(), "╔");
}

#[test]
fn long_names_and_wide_characters_stay_inside_the_status_bar() {
    use apiman_core::collection::{Collection, PathAccess};
    use apiman_tui::app::Workspace;

    // The directory name is long and has wide characters. The status bar must fit it.
    let base = tempfile::tempdir().unwrap();
    let root = base
        .path()
        .join("東京-collection-with-a-very-long-name-that-cannot-fit");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("opencollection.yml"), "").unwrap();
    let collection = Collection::scan(&root, &PathAccess::default()).unwrap();

    let mut state = blank_state();
    state.workspace = Some(Workspace::new(
        std::sync::Arc::new(collection),
        Some("環境-with-a-long-environment-name".into()),
    ));
    let mut screen = Screen::new(60, 16, state);
    screen.drive(Vec::new());
    let status_row = screen.text().lines().last().unwrap().to_owned();
    // The buffer has a fixed number of cells per row. A long part is cut with an ellipsis, so the
    // row never runs into the next line. The width rule itself is tested in `text::fit`.
    assert_eq!(screen.buffer().area.width, 60);
    assert!(status_row.contains('…'), "no ellipsis: {status_row}");
    assert!(status_row.contains("env"), "{status_row}");
}
