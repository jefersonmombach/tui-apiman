//! The mouse rows of workspace-ui.md (SC-003, FR-029, FR-030). Each test draws one frame, so the
//! regions are the ones that the user sees, and then sends the mouse event.

mod support;

use std::fs;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::i18n::I18nCatalog;
use apiman_tui::app::TaskKind;
use apiman_tui::app::{
    Action, AppState, Dialog, DialogKind, Effect, Focus, Overlay, Workspace, update,
};
use apiman_tui::input::mouse;
use apiman_tui::preferences::Preferences;
use apiman_tui::render::layout::{HitTarget, LayoutCache};
use apiman_tui::render::theme::Theme;
use apiman_tui::tasks::files::execute_open;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use support::fake;

fn state_with(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Mouse\n",
    )
    .unwrap();
    for (name, mode) in files {
        fs::write(dir.path().join(name), fake::request_text(mode)).unwrap();
    }
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

/// Draws one frame of 100 by 30 and returns its regions.
fn draw(state: &AppState) -> LayoutCache {
    let catalog = I18nCatalog::english();
    let theme = Theme::new(false, true);
    let mut cache = LayoutCache::default();
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|frame| apiman_tui::render::draw(frame, state, &catalog, &theme, &mut cache))
        .unwrap();
    cache
}

/// The first point inside the region of the target.
fn point_of(cache: &LayoutCache, target: HitTarget) -> (u16, u16) {
    let (area, _) = cache
        .regions
        .iter()
        .find(|(_, region)| *region == target)
        .unwrap_or_else(|| panic!("no region for {target:?}"));
    let Rect { x, y, .. } = *area;
    (x, y)
}

fn mouse_at(kind: MouseEventKind, (column, row): (u16, u16)) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

fn click(column: u16, row: u16) -> MouseEvent {
    mouse_at(MouseEventKind::Down(MouseButton::Left), (column, row))
}

fn wheel_down(column: u16, row: u16) -> MouseEvent {
    mouse_at(MouseEventKind::ScrollDown, (column, row))
}

#[test]
fn a_click_on_a_request_in_the_tree_opens_it() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast"), ("b.yml", "fast")]);
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::TreeRow(0));
    let action = mouse::action(click(at.0, at.1), &state, &cache).expect("the click has an action");
    let effects = update(&mut state, action).effects;
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Open(_))),
        "the request opens"
    );
    assert_eq!(state.focus, Focus::Tree);
}

#[test]
fn a_click_on_a_panel_moves_the_focus_there() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::Panel(Focus::Response));
    let action = mouse::action(click(at.0 + 2, at.1 + 2), &state, &cache).unwrap();
    update(&mut state, action);
    assert_eq!(state.focus, Focus::Response);
}

#[test]
fn the_wheel_moves_the_area_under_the_pointer_and_keeps_the_focus() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    state.focus = Focus::Tree;
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::Panel(Focus::Response));
    let action = mouse::action(wheel_down(at.0 + 2, at.1 + 2), &state, &cache).unwrap();
    assert!(matches!(action, Action::ResponseMove(3)), "{action:?}");
    update(&mut state, action);
    assert_eq!(state.focus, Focus::Tree, "the focus stays");
}

#[test]
fn a_click_outside_an_open_dialog_has_no_effect() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    state.dialog = Some(Dialog::new(DialogKind::UnsavedEdits));
    state.overlay = Some(Overlay::Confirmation);
    let cache = draw(&state);
    assert!(mouse::action(click(0, 0), &state, &cache).is_none());
}

#[test]
fn a_click_on_a_dialog_button_chooses_that_button() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    state.dialog = Some(Dialog::new(DialogKind::UnsavedEdits));
    state.overlay = Some(Overlay::Confirmation);
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::Button(1));
    let action = mouse::action(click(at.0, at.1), &state, &cache).unwrap();
    assert!(matches!(action, Action::DialogChoose(1)), "{action:?}");
    update(&mut state, action);
    assert!(
        state.dialog_result.is_some(),
        "the dialog ends with its choice"
    );
    assert!(state.overlay.is_none());
}

#[test]
fn the_wheel_scrolls_the_help_while_it_is_open() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    state.overlay = Some(Overlay::Help);
    let cache = draw(&state);
    let action = mouse::action(wheel_down(5, 5), &state, &cache).unwrap();
    update(&mut state, action);
    assert_eq!(state.help_scroll, 3);
}

/// Opens a request the way the runtime does.
fn open(state: &mut AppState, path: &str) {
    let Effect::Open(job) = update(state, Action::OpenRequest(std::path::PathBuf::from(path)))
        .effects
        .remove(0)
    else {
        panic!("not an open job");
    };
    let generation = job.generation;
    let event = execute_open(&job);
    update(
        state,
        Action::Task {
            kind: TaskKind::Open,
            generation,
            event,
        },
    );
}

#[test]
fn a_click_on_an_editor_tab_moves_to_that_tab() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    open(&mut state, "a.yml");
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::Tab(1));
    let action = mouse::action(click(at.0, at.1), &state, &cache).expect("the tab has an action");
    update(&mut state, action);
    assert_eq!(
        state.workspace.as_ref().unwrap().open.as_ref().unwrap().tab,
        1
    );
}

#[test]
fn a_click_on_a_field_selects_it_and_starts_its_edit() {
    let (_dir, mut state) = state_with(&[("a.yml", "fast")]);
    open(&mut state, "a.yml");
    let cache = draw(&state);
    let at = point_of(&cache, HitTarget::Field(1));
    let action = mouse::action(click(at.0, at.1), &state, &cache).expect("the field has an action");
    update(&mut state, action);
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.field, 1);
    assert_eq!(state.focus, Focus::Editor);
}
