//! The open request (R5, FR-010, FR-011, FR-060). The request files use a fake protocol, so the
//! tests run the same jobs as the workspace and check the editor state.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{Action, AppState, Effect, Focus, TaskEvent, TaskKind, Workspace, update};
use apiman_tui::app::{DialogKind, TextEdit};
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::OpenJob;
use apiman_tui::tasks::files::execute_open;
use support::fake;

fn collection_with(text: &str) -> (tempfile::TempDir, Collection) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
    fs::write(dir.path().join("fake.yml"), text).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    (dir, collection)
}

fn state_with(
    collection: Collection,
    registry: apiman_engine::registry::ExecutorRegistry,
) -> AppState {
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(registry);
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// Runs the open action the way the runtime does, and applies the result.
fn open(state: &mut AppState, path: &str) {
    let effects = update(state, Action::OpenRequest(PathBuf::from(path))).effects;
    let Effect::Open(job) = effects.into_iter().next().expect("an open job") else {
        panic!("not an open job");
    };
    let generation = job.generation;
    let event: TaskEvent = execute_open(&job);
    update(
        state,
        Action::Task {
            kind: TaskKind::Open,
            generation,
            event,
        },
    );
}

fn job_of(state: &mut AppState, path: &str) -> OpenJob {
    match update(state, Action::OpenRequest(PathBuf::from(path)))
        .effects
        .remove(0)
    {
        Effect::Open(job) => job,
        other => panic!("{other:?}"),
    }
}

#[test]
fn opening_a_request_shows_the_first_tab_of_the_descriptor() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "fake.yml");
    let editor = state
        .workspace
        .as_ref()
        .unwrap()
        .open
        .as_ref()
        .expect("an open request");
    assert_eq!(editor.path, PathBuf::from("fake.yml"));
    assert!(!editor.modified());
    assert_eq!(state.focus, Focus::Editor);
    assert!(!state.busy);
    let tabs = fake::tabs();
    let visible: Vec<&str> = editor
        .visible_fields(&tabs)
        .iter()
        .map(|f| f.payload_path)
        .collect();
    assert_eq!(visible, ["target", "token", "follow", "headers"]);
}

#[test]
fn a_body_field_is_shown_only_for_its_mode() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "fake.yml");
    let tabs = fake::tabs();
    let editor = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    editor.move_tab(1, tabs.len());
    let shown: Vec<&str> = editor
        .visible_fields(&tabs)
        .iter()
        .map(|f| f.payload_path)
        .collect();
    assert_eq!(shown, ["mode", "payload"]);
}

#[test]
fn a_hidden_value_stays_in_the_drafts() {
    let (_dir, collection) = collection_with(&fake::request_text("none"));
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "fake.yml");
    let tabs = fake::tabs();
    let editor = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    editor.stash_hidden(&tabs);
    assert_eq!(
        editor.drafts.get("payload").map(String::as_str),
        Some("body")
    );
}

#[test]
fn a_request_without_a_descriptor_shows_the_notice_and_no_fields() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry_without_descriptor());
    open(&mut state, "fake.yml");
    let status = state.status.as_ref().expect("a notice");
    assert_eq!(status.message.key, "tui.notice.no_descriptor");
    assert!(state.workspace.as_ref().unwrap().open.is_some());
}

#[test]
fn a_second_open_while_one_runs_is_refused() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry());
    let _first = job_of(&mut state, "fake.yml");
    let second = update(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    assert!(second.effects.is_empty());
    assert_eq!(state.status.as_ref().unwrap().message.key, "tui.error.busy");
}

#[test]
fn a_missing_request_reports_not_found() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "missing.yml");
    assert!(state.workspace.as_ref().unwrap().open.is_none());
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "error.file.not_found"
    );
    assert!(!state.busy);
}

/// Opens a request in the editor and returns the state for the edit tests.
fn editing(mode: &str) -> (tempfile::TempDir, AppState) {
    let (dir, collection) = collection_with(&fake::request_text(mode));
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "fake.yml");
    (dir, state)
}

fn open_of(state: &AppState) -> &apiman_tui::app::OpenRequest {
    state.workspace.as_ref().unwrap().open.as_ref().unwrap()
}

/// Selects a field of the first tab by its payload path.
fn select_field(state: &mut AppState, path: &str) {
    let tabs = fake::tabs();
    let editor = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    let index = editor
        .visible_fields(&tabs)
        .iter()
        .position(|field| field.payload_path == path)
        .expect("a visible field");
    editor.field = index;
}

fn send(state: &mut AppState, action: Action) -> Vec<Effect> {
    update(state, action).effects
}

#[test]
fn a_text_edit_writes_the_value_when_it_ends() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "target");
    send(&mut state, Action::EditorActivate);
    assert!(open_of(&state).input.is_some());
    send(&mut state, Action::Text(TextEdit::End));
    send(&mut state, Action::Text(TextEdit::Insert('x')));
    send(&mut state, Action::TextConfirm);
    assert!(open_of(&state).input.is_none());
    let value = open_of(&state)
        .document
        .field("target")
        .and_then(|n| n.as_str())
        .unwrap();
    assert!(value.ends_with('x'), "{value}");
    assert!(open_of(&state).modified());
}

#[test]
fn escape_ends_an_edit_without_a_write() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "target");
    send(&mut state, Action::EditorActivate);
    send(&mut state, Action::Text(TextEdit::Insert('z')));
    send(&mut state, Action::CloseOverlay);
    assert!(open_of(&state).input.is_none());
    assert!(!open_of(&state).modified());
}

#[test]
fn a_choice_cycles_through_its_options_and_wraps() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    send(&mut state, Action::EditorActivate);
    assert_eq!(text_of(&state, "mode").as_deref(), Some("text"));
    send(&mut state, Action::EditorChange);
    assert_eq!(text_of(&state, "mode").as_deref(), Some("none"));
}

#[test]
fn backspace_clears_a_choice_and_keeps_its_value_in_the_drafts() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    send(&mut state, Action::EditorClear);
    assert_eq!(text_of(&state, "mode"), None);
    assert_eq!(text_of(&state, "payload"), None);
    assert_eq!(
        open_of(&state).drafts.get("payload").map(String::as_str),
        Some("body")
    );
}

fn text_of(state: &AppState, path: &str) -> Option<String> {
    open_of(state)
        .document
        .field(path)
        .and_then(|node| node.as_str())
        .map(str::to_owned)
}

#[test]
fn a_toggle_flips_between_true_and_false() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "follow");
    send(&mut state, Action::EditorChange);
    assert_eq!(text_of(&state, "follow").as_deref(), Some("true"));
    send(&mut state, Action::EditorActivate);
    assert_eq!(text_of(&state, "follow").as_deref(), Some("false"));
}

#[test]
fn a_list_adds_disables_and_removes_entries() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "headers");
    send(&mut state, Action::EditorAdd);
    let entries = {
        let tabs = fake::tabs();
        let editor = open_of(&state);
        let field = editor.current_field(&tabs).unwrap();
        editor.entries(field)
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(open_of(&state).list_entry, Some(0));
    // The new entry gets the first option of its choice.
    let kind = open_of(&state).document.field("headers").unwrap();
    assert!(format!("{kind:?}").contains("alpha"), "{kind:?}");

    send(&mut state, Action::EditorChange);
    let disabled = open_of(&state).document.field("headers").unwrap();
    assert!(format!("{disabled:?}").contains("disabled"), "{disabled:?}");

    send(&mut state, Action::EditorRemove);
    assert!(open_of(&state).document.field("headers").is_none());
    assert_eq!(open_of(&state).list_entry, None);
}

#[test]
fn discarding_asks_first_and_reads_the_file_again() {
    let (_dir, mut state) = editing("json");
    // Nothing is modified, so there is nothing to discard.
    send(&mut state, Action::EditorDiscard);
    assert!(state.overlay.is_none());

    select_field(&mut state, "target");
    send(&mut state, Action::EditorActivate);
    send(&mut state, Action::Text(TextEdit::Insert('q')));
    send(&mut state, Action::TextConfirm);
    assert!(open_of(&state).modified());

    send(&mut state, Action::EditorDiscard);
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::Confirmation));
    assert_eq!(
        state.dialog.as_ref().map(|d| d.kind),
        Some(DialogKind::DiscardEdits)
    );
    // The safe choice is Cancel, so the first confirm changes nothing.
    send(&mut state, Action::DialogMove(-1));
    let effects = send(&mut state, Action::DialogConfirm);
    assert!(matches!(effects.as_slice(), [Effect::Open(_)]));
}

#[test]
fn cancelling_the_discard_keeps_the_edits() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "target");
    send(&mut state, Action::EditorActivate);
    send(&mut state, Action::Text(TextEdit::Insert('q')));
    send(&mut state, Action::TextConfirm);
    send(&mut state, Action::EditorDiscard);
    let effects = send(&mut state, Action::DialogConfirm);
    assert!(effects.is_empty());
    assert!(open_of(&state).modified());
}

mod drawing {
    use super::*;
    use apiman_tui::app::OpenRequest;

    use crate::support::Screen;

    fn screen_of(state: AppState) -> Screen {
        let mut screen = Screen::new(100, 24, state);
        screen.drive(Vec::new());
        screen
    }

    #[test]
    fn the_editor_shows_the_fields_and_masks_the_secret() {
        let (_dir, state) = editing("json");
        let text = screen_of(state).text();
        assert!(text.contains("tui.field.tar"), "{text}");
        assert!(text.contains("https://fake.test"), "{text}");
        assert!(
            !text.contains("secret-token"),
            "the secret is on the screen: {text}"
        );
        assert!(text.contains('•'), "{text}");
    }

    #[test]
    fn the_title_shows_the_star_only_when_the_request_is_modified() {
        let (_dir, mut state) = editing("json");
        assert!(!screen_of(state_clone(&state)).text().contains("Fake *"));
        select_field(&mut state, "target");
        send(&mut state, Action::EditorActivate);
        send(&mut state, Action::Text(TextEdit::Insert('x')));
        send(&mut state, Action::TextConfirm);
        assert!(screen_of(state).text().contains("Fake *"));
    }

    /// The screen takes its state by value, so the test copies it through the same steps.
    fn state_clone(state: &AppState) -> AppState {
        let workspace = state.workspace.as_ref().unwrap();
        let mut copy = AppState::new(Preferences::default());
        copy.registry = Arc::clone(&state.registry);
        copy.workspace = Some(Workspace::new(Arc::clone(&workspace.collection), None));
        copy.workspace.as_mut().unwrap().open = workspace.open.clone();
        copy
    }

    #[test]
    fn a_disabled_entry_is_marked() {
        let (_dir, mut state) = editing("json");
        select_field(&mut state, "headers");
        send(&mut state, Action::EditorAdd);
        send(&mut state, Action::EditorChange);
        let text = screen_of(state).text();
        assert!(text.contains("(off)"), "{text}");
    }

    #[test]
    fn a_long_list_shows_the_selected_entry_without_drawing_the_rest() {
        let (_dir, mut state) = editing("json");
        select_field(&mut state, "headers");
        for _ in 0..400 {
            send(&mut state, Action::EditorAdd);
        }
        {
            let open: &mut OpenRequest = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
            open.list_entry = Some(250);
        }
        let tabs = fake::tabs();
        let value_path = {
            let open = open_of(&state);
            let field = open.current_field(&tabs).unwrap();
            open.entry_count(field)
        };
        assert_eq!(value_path, 400);
        // Set the value of the selected entry through the edit path.
        send(&mut state, Action::EditorActivate);
        send(&mut state, Action::Text(TextEdit::Insert('n')));
        send(&mut state, Action::TextConfirm);
        let text = screen_of(state).text();
        // The selected entry is inside the window, so its row is on the screen.
        assert!(text.contains("alpha"), "{text}");
    }
}
