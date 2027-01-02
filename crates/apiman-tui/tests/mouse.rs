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
use crossterm::event::KeyCode;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::layout::Rect;
use support::places::{requests, scanned};
use support::{Screen, fake};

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

// The tests below use the real event loop, with clicks at the texts that the user sees (SC-003).

#[test]
fn the_mouse_does_the_tasks_of_the_keys() {
    let (dir, _) = requests(&[
        ("a.yml", "echo"),
        ("users/b.yml", "fast"),
        ("users/c.yml", "fast"),
    ]);
    let first = fake::request_text("echo").replace("name: Fake", "name: First");
    let first = first + "  headers:\n    - {name: X-One, value: one, kind: alpha}\n";
    fs::write(dir.path().join("a.yml"), first).unwrap();
    fs::create_dir(dir.path().join("environments")).unwrap();
    fs::write(dir.path().join("environments/dev.yml"), "name: dev\n").unwrap();
    let mut screen = Screen::new(120, 34, scanned(dir.path()));
    screen.live(async |user| {
        // The environment in the status bar.
        user.click("no env");
        user.sees("dev").await;
        user.click("dev");
        user.sees("env: dev").await;

        user.click("First");
        user.sees("https://fake.test").await;
        user.click("https://fake.test");
        user.key(KeyCode::End);
        user.typed("/x");
        // A click on another place keeps the text.
        user.click("X-One");
        user.sees("https://fake.test/x").await;
        user.key(KeyCode::End);
        user.typed("Z");
        user.key(KeyCode::Enter);
        user.sees("X-OneZ: one").await;
        user.click("alpha");
        user.sees(">* alpha").await;
        // A click outside of the list closes it, and nothing changes.
        user.click("No response yet");
        user.loses(">* alpha").await;
        user.sees("alpha X-OneZ").await;
        user.click("alpha");
        user.sees(">* alpha").await;
        user.click("   beta");
        user.sees("beta X-OneZ").await;
        user.click(": one");
        user.key(KeyCode::Esc);

        // A hint is a button, and the tabs and the rows of the response answer too.
        user.click("F5  Send");
        user.sees("first line").await;
        user.click(" Headers  Body");
        user.click("Headers");
        user.sees("authorization").await;
        user.click("Assertions");
        user.sees("no assertions").await;

        // A folder opens and closes, and a run of it gives a list of results.
        user.click("▸ users");
        user.sees("▾ users").await;
        user.sees("• Fake").await;
        user.click("▾ users");
        user.sees("▸ users").await;
        user.click("F6  Run");
        user.sees("2. Fake").await;
        // The rows of a run in progress open nothing, so wait for its end.
        user.loses("Run: ").await;
        user.click("2. Fake");
        user.sees("1 ok").await;
    });
    assert_eq!(screen.state.response.as_ref().unwrap().entry, 1);
    assert_eq!(screen.state.focus, Focus::Response);
}

#[test]
fn the_wheel_moves_only_the_area_below_the_pointer() {
    let (_dir, state) = requests(&[("a.yml", "size-8"), ("b.yml", "fast")]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.key(KeyCode::Enter);
        user.sees("╔ Fake").await;
        user.key(KeyCode::F(5));
        user.sees("xxxx").await;
        user.wheel_down("xxxx");
        user.sees(" 4 xxxx").await;
        user.loses(" 3 xxxx").await;
        user.wheel_down("https://fake.test");
        user.settle().await;
    });
    assert_eq!(screen.state.focus, Focus::Editor, "the focus stays");
    assert_eq!(screen.state.response.as_ref().unwrap().top, 3);
    assert_eq!(open_field(&screen.state), 3);
}

fn open_field(state: &AppState) -> usize {
    state
        .workspace
        .as_ref()
        .unwrap()
        .open
        .as_ref()
        .unwrap()
        .field
}

#[test]
fn a_dialog_takes_only_the_clicks_on_its_buttons_and_on_the_hints() {
    let (dir, state) = requests(&[("a.yml", "fast"), ("b.yml", "fast")]);
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.click("Delete");
        user.sees("Delete the selected item?").await;
        user.click("No res");
        user.click("• Fake");
        user.settle().await;
        assert!(user.text().contains("Delete the selected item?"));
        user.click("Cancel");
        user.loses("Delete the selected item?").await;
        assert!(dir.path().join("a.yml").is_file());

        // A row of the preferences changes with a click.
        user.key(KeyCode::F(9));
        user.sees("Preferences").await;
        let before = user.text();
        user.click("Mouse");
        user.until("a change of the form", |screen| screen != before)
            .await;
        user.key(KeyCode::Esc);
    });
    assert!(screen.state.overlay.is_none());
}

#[test]
fn the_mouse_works_in_the_git_panel() {
    let (dir, state) = requests(&[("a.yml", "fast")]);
    let init = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .status();
    assert!(init.unwrap().success());
    let rows: String = (0..60).map(|row| format!("row {row:02}\n")).collect();
    fs::write(dir.path().join("notes.txt"), rows).unwrap();
    let mut screen = Screen::new(120, 34, state);
    screen.live(async |user| {
        user.ctrl('g');
        user.sees("notes.txt").await;
        user.click("notes.txt");
        user.sees("+row 00").await;
        user.wheel_down("+row 00");
        user.loses("diff --git").await;
        user.click("Stage");
        user.sees("Staged").await;
        user.click("Press c to write");
        user.typed("By mouse");
        user.sees("By mouse").await;
        user.click("Done");
        user.settle().await;
    });
    let panel = screen.state.git.as_ref().unwrap();
    assert_eq!(panel.message.text(), "By mouse");
    assert!(!panel.editing);
}

/// The buttons of the token section and of the sign-in dialog do what their keys do (feature 006).
#[test]
fn the_buttons_of_the_authorization_do_the_actions_of_their_keys() {
    use apiman_tui::app::TokenButton;
    use apiman_tui::app::sign_in::Listening;
    use support::{identity, places};
    let auth = identity::section(2, "client_credentials", &[]);
    let dir = identity::collection(&[("a.yml", &identity::request("a", &auth))]);
    let (mut state, _) = identity::state(dir.path());
    identity::open(&mut state, Action::OpenRequest("a.yml".into()), false);
    // The section is below the fields, so the cursor goes to its row.
    update(&mut state, Action::EditorMove(isize::MAX));
    let cache = draw(&state);
    let at = |cache: &LayoutCache, state: &AppState, target| {
        let (column, row) = point_of(cache, target);
        mouse::action(click(column, row), state, cache)
    };
    for button in [
        TokenButton::Get,
        TokenButton::Refresh,
        TokenButton::Clear,
        TokenButton::Reveal,
    ] {
        let found = at(&cache, &state, HitTarget::TokenButton(button));
        assert!(
            matches!(found, Some(Action::TokenClick(clicked)) if clicked == button),
            "{found:?}"
        );
    }
    let token = HitTarget::TokenButton(TokenButton::Get);
    let (column, row) = point_of(&cache, token);
    places::show_sign_in(&mut state, Listening::Waiting);
    let cache = draw(&state);
    let found = [0, 1, 2].map(|index| at(&cache, &state, HitTarget::Button(index)));
    assert!(matches!(
        found,
        [
            Some(Action::SignInCopy),
            Some(Action::SignInConfirm),
            Some(Action::SignInCancel)
        ]
    ));
    // The dialog covers the token section, so its buttons do not answer.
    assert!(mouse::action(click(column, row), &state, &cache).is_none());
    let wheel = mouse::action(wheel_down(column, row), &state, &cache);
    assert!(matches!(wheel, Some(Action::SignInScroll(3))), "{wheel:?}");
}
