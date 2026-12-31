//! The look of the workspace (FR-112 to FR-116): the surfaces, the colors with a meaning, the
//! screen without color, the key hints, and the cursor of a text field.

mod support;

use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::{Action, AppState, Focus, Overlay, update};
use apiman_tui::input::keys::Command;
use apiman_tui::input::{Input, mouse};
use apiman_tui::render::hints::{binding_of, hints};
use apiman_tui::render::layout::{HitTarget, LayoutCache};
use apiman_tui::render::theme::Theme;
use apiman_tui::runtime::action_for;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use support::places::{open, places, state};

const COLOR: Theme = Theme {
    color: true,
    rich: true,
};
const PLAIN: Theme = Theme {
    color: false,
    rich: true,
};

fn draw(state: &AppState, theme: &Theme) -> (Buffer, LayoutCache) {
    let catalog = I18nCatalog::english();
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(110, 30)).unwrap();
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, state, &catalog, theme, &mut cache))
        .unwrap();
    (terminal.backend().buffer().clone(), cache)
}

fn row_text(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// The background of the first cell of a target.
fn back_of(buffer: &Buffer, cache: &LayoutCache, target: HitTarget) -> Color {
    let (area, _) = cache.regions.iter().find(|(_, t)| *t == target).unwrap();
    buffer[(area.right() - 1, area.y)].bg
}

#[test]
fn each_hint_has_a_key_that_works_in_its_place_and_a_text() {
    let catalog = I18nCatalog::english();
    for (place, _dir, state) in places() {
        assert!(!hints(&state).is_empty(), "{place}");
        for (command, name) in hints(&state) {
            let binding = binding_of(*command).unwrap_or_else(|| panic!("{command:?}: no key"));
            let input = Input::Key(binding.code, binding.modifiers);
            assert_eq!(
                format!("{:?}", action_for(&input, &state)),
                format!("{:?}", Some(command.action())),
                "{place}: {command:?}"
            );
            assert_ne!(catalog.get(name), *name, "{name} has no text");
        }
    }
}

#[test]
fn a_new_request_is_visible_as_a_hint_and_a_click_starts_it() {
    let (_dir, mut state) = state();
    let (buffer, cache) = draw(&state, &COLOR);
    let row = row_text(&buffer, 28);
    assert!(row.contains(" a  New request "), "{row}");
    assert!(row.contains(" A  New folder "), "{row}");
    assert!(row.trim_end().ends_with("F1  Help"), "{row}");
    let target = HitTarget::Hint(Command::NewRequest);
    let (area, _) = cache.regions.iter().find(|(_, t)| *t == target).unwrap();
    let event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: area.x + 1,
        row: area.y,
        modifiers: KeyModifiers::NONE,
    };
    let action = mouse::action(event, &state, &cache).unwrap();
    update(&mut state, action);
    assert_eq!(state.overlay, Some(Overlay::NameInput));
}

#[test]
fn a_click_on_the_environment_opens_the_selector() {
    let (_dir, state) = state();
    let (_, cache) = draw(&state, &COLOR);
    let target = HitTarget::EnvironmentSelector;
    let (area, _) = cache.regions.iter().find(|(_, t)| *t == target).unwrap();
    let event = MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: area.x,
        row: area.y,
        modifiers: KeyModifiers::NONE,
    };
    assert!(matches!(
        mouse::action(event, &state, &cache),
        Some(Action::OpenEnvironment)
    ));
}

#[test]
fn the_focus_and_the_surfaces_have_their_own_colors() {
    let (_dir, mut state) = state();
    open(&mut state);
    let (buffer, cache) = draw(&state, &COLOR);
    let navy = COLOR.title(true).bg.unwrap();
    // Only the title row of the panel with the focus is navy.
    assert_eq!(
        back_of(&buffer, &cache, HitTarget::Panel(Focus::Editor)),
        navy
    );
    for other in [Focus::Tree, Focus::Response] {
        let back = back_of(&buffer, &cache, HitTarget::Panel(other));
        assert_eq!(back, COLOR.title(false).bg.unwrap(), "{other:?}");
    }
    // A field is on paper, the selected field has the selection, and the form is gray.
    let paper = COLOR.paper().bg.unwrap();
    assert_eq!(back_of(&buffer, &cache, HitTarget::Field(0)), navy);
    assert_eq!(back_of(&buffer, &cache, HitTarget::Field(1)), paper);
    assert_ne!(paper, COLOR.body().bg.unwrap());
    // The selection of the tree stays visible without the focus, in a different color.
    let off = COLOR.selected_off().bg.unwrap();
    let selected = state
        .workspace
        .as_ref()
        .unwrap()
        .tree
        .selected_index()
        .unwrap();
    assert_eq!(back_of(&buffer, &cache, HitTarget::TreeRow(selected)), off);
}

#[test]
fn an_edit_shows_its_cursor_and_its_own_color() {
    let (_dir, mut state) = state();
    open(&mut state);
    update(&mut state, support::places::click_field(1));
    for (theme, plain) in [(COLOR, false), (PLAIN, true)] {
        let (buffer, cache) = draw(&state, &theme);
        let target = HitTarget::Field(1);
        let (area, _) = cache.regions.iter().find(|(_, t)| *t == target).unwrap();
        let cursors = area
            .positions()
            .skip(15)
            .filter(|position| {
                let cell = &buffer[*position];
                if plain {
                    cell.modifier.contains(Modifier::REVERSED)
                } else {
                    Some(cell.bg) == theme.cursor().bg
                }
            })
            .count();
        assert_eq!(cursors, 1, "color: {}", !plain);
    }
}

#[test]
fn no_place_uses_a_color_without_color() {
    for (place, _dir, state) in places() {
        let (buffer, _) = draw(&state, &PLAIN);
        for cell in buffer.content() {
            assert_eq!((cell.fg, cell.bg), (Color::Reset, Color::Reset), "{place}");
        }
    }
}

#[test]
fn the_colors_change_no_text() {
    for (place, _dir, state) in places() {
        let (colored, _) = draw(&state, &COLOR);
        let (plain, _) = draw(&state, &PLAIN);
        // The status bar has a separator without color, so its row differs.
        for y in 0..29 {
            assert_eq!(row_text(&colored, y), row_text(&plain, y), "{place}");
        }
    }
}

/// The list opens below its field. Without space there, it opens above the field, and each row
/// stays on the screen.
#[test]
fn the_list_of_a_choice_is_next_to_its_field() {
    use apiman_tui::app::{Action, update};
    for height in [16, 24, 40] {
        let (_dir, mut state) = support::places::state();
        support::places::open(&mut state);
        update(&mut state, Action::TabMove(1));
        update(&mut state, Action::EditorActivate);
        let mut screen = support::Screen::new(80, height, state);
        screen.drive(Vec::new());
        let text = screen.text();
        let rows: Vec<&str> = text.lines().collect();
        let row_of = |wanted: &str| {
            let found = rows.iter().position(|row| row.contains(wanted));
            found.unwrap_or_else(|| panic!("no {wanted} in {height} rows:\n{text}"))
        };
        let (field, first, last) = (row_of("tui.field.mod"), row_of("(none)"), row_of("  text"));
        assert_eq!(last, first + 3, "{text}");
        assert!(first == field + 2 || last < field || height == 16, "{text}");
    }
}
