//! The look of the workspace (FR-112 to FR-116): the surfaces, the colors with a meaning, the
//! screen without color, the key hints, and the cursor of a text field.

mod support;

use std::fs;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::{
    Action, AppState, Dialog, DialogKind, Effect, Focus, Overlay, TaskKind, Workspace, update,
};
use apiman_tui::input::keys::Command;
use apiman_tui::input::{Input, mouse};
use apiman_tui::preferences::Preferences;
use apiman_tui::render::hints::{binding_of, hints};
use apiman_tui::render::layout::{HitTarget, LayoutCache};
use apiman_tui::render::theme::Theme;
use apiman_tui::runtime::action_for;
use apiman_tui::tasks::files::execute_open;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use support::fake;

const COLOR: Theme = Theme {
    color: true,
    rich: true,
};
const PLAIN: Theme = Theme {
    color: false,
    rich: true,
};

fn state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Look\n",
    )
    .unwrap();
    fs::write(dir.path().join("fake.yml"), fake::request_text("fast")).unwrap();
    fs::create_dir(dir.path().join("users")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

fn open(state: &mut AppState) {
    let effects = update(state, Action::OpenRequest("fake.yml".into())).effects;
    let Some(Effect::Open(job)) = effects.into_iter().next() else {
        panic!("not an open job");
    };
    let generation = job.generation;
    let event = execute_open(&job);
    let kind = TaskKind::Open;
    update(
        state,
        Action::Task {
            kind,
            generation,
            event,
        },
    );
    state.focus = Focus::Editor;
}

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

/// The states of the workspace that have their own hints.
fn places() -> Vec<(&'static str, tempfile::TempDir, AppState)> {
    let mut places = Vec::new();
    let mut add = |name, change: &dyn Fn(&mut AppState)| {
        let (dir, mut state) = state();
        change(&mut state);
        places.push((name, dir, state));
    };
    add("tree", &|_| {});
    add("no collection", &|state| state.workspace = None);
    add("editor", &open);
    add("editor without a request", &|state| {
        state.focus = Focus::Editor;
    });
    add("edit", &|state| {
        open(state);
        update(state, Action::EditorClick(1));
        assert!(
            state
                .workspace
                .as_ref()
                .unwrap()
                .open
                .as_ref()
                .unwrap()
                .input
                .is_some()
        );
    });
    add("find", &|state| {
        update(state, Command::TreeFind.action());
    });
    add("git", &|state| {
        update(state, Action::GitToggle);
    });
    add("commit message", &|state| {
        update(state, Action::GitToggle);
        update(state, Action::GitEdit);
    });
    add("dialog", &|state| {
        state.dialog = Some(Dialog::new(DialogKind::UnsavedEdits));
        state.overlay = Some(Overlay::Confirmation);
    });
    add("name", &|state| {
        update(state, Action::NewRequest);
        assert_eq!(state.overlay, Some(Overlay::NameInput));
    });
    add("help", &|state| state.overlay = Some(Overlay::Help));
    add("log", &|state| state.overlay = Some(Overlay::LogViewer));
    add("preferences", &|state| {
        update(state, Command::OpenPreferences.action());
        assert_eq!(state.overlay, Some(Overlay::Preferences));
    });
    places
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
    update(&mut state, Action::EditorClick(1));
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
