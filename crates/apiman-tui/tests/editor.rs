//! The open request (R5, FR-010, FR-011, FR-060). The request files use a fake protocol, so the
//! tests run the same jobs as the workspace and check the editor state.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{Action, AppState, Effect, Focus, TaskEvent, TaskKind, Workspace, update};
use apiman_tui::app::{DialogKind, Overlay, TextEdit};
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::OpenJob;
use apiman_tui::tasks::files::execute_open;
use apiman_tui::tasks::files::execute_save;
use support::{Screen, fake};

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
fn a_hidden_value_stays_in_the_request() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    choose(&mut state, "none");
    assert_eq!(open_of(&state).visible_fields(&fake::tabs()).len(), 1);
    choose(&mut state, "text");
    assert_eq!(open_of(&state).visible_fields(&fake::tabs()).len(), 2);
    assert_eq!(text_of(&state, "payload").as_deref(), Some("body"));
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
fn escape_ends_an_edit_and_keeps_the_text() {
    let (_dir, mut state) = editing("json");
    select_field(&mut state, "target");
    send(&mut state, Action::EditorActivate);
    send(&mut state, Action::Text(TextEdit::Insert('z')));
    send(&mut state, Action::CloseOverlay);
    assert!(open_of(&state).input.is_none());
    assert!(open_of(&state).modified());
}

/// Opens the list of the selected choice, and selects the row of this value.
fn choose(state: &mut AppState, value: &str) {
    send(state, Action::EditorActivate);
    assert_eq!(state.overlay, Some(Overlay::ChoiceList));
    let list = state.choices.as_ref().unwrap();
    let row = list
        .options
        .iter()
        .position(|option| option.as_deref().unwrap_or("(none)") == value);
    send(state, Action::DialogMove(isize::MIN));
    send(state, Action::DialogMove(row.unwrap() as isize));
    send(state, Action::DialogConfirm);
    assert_eq!(state.overlay, None);
}

#[test]
fn a_choice_opens_the_list_of_its_values_and_changes_only_after_a_selection() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    for open in [Action::EditorActivate, Action::EditorChange] {
        send(&mut state, open);
        let list = state.choices.as_ref().unwrap();
        let options: Vec<_> = list.options.iter().map(|o| o.as_deref()).collect();
        assert_eq!(options, [None, Some("none"), Some("json"), Some("text")]);
        assert_eq!((list.current, list.cursor), (Some(2), 2));
        // A move changes nothing in the request, and Escape keeps the old value.
        send(&mut state, Action::DialogMove(1));
        send(&mut state, Action::CloseOverlay);
        assert_eq!(text_of(&state, "mode").as_deref(), Some("json"));
    }
    choose(&mut state, "json");
    assert!(!open_of(&state).modified(), "the same value is no edit");
    choose(&mut state, "text");
    assert_eq!(text_of(&state, "mode").as_deref(), Some("text"));
    assert!(open_of(&state).modified());
}

#[test]
fn the_empty_row_clears_a_choice_and_its_section_comes_back() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    choose(&mut state, "(none)");
    assert_eq!(text_of(&state, "mode"), None);
    assert_eq!(text_of(&state, "payload"), None);
    choose(&mut state, "text");
    assert_eq!(text_of(&state, "mode").as_deref(), Some("text"));
    assert_eq!(text_of(&state, "payload").as_deref(), Some("body"));
}

#[test]
fn a_list_of_an_older_request_changes_nothing() {
    let (_dir, mut state) = editing("json");
    send(&mut state, Action::TabMove(1));
    select_field(&mut state, "mode");
    send(&mut state, Action::EditorActivate);
    send(&mut state, Action::DialogMove(1));
    let editor = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    editor.path = PathBuf::from("other.yml");
    send(&mut state, Action::DialogConfirm);
    assert!(!open_of(&state).modified());
    assert_eq!(state.overlay, None);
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
        open_of(&state)
            .drafts
            .get("payload")
            .and_then(|node| node.as_str()),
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

/// Runs the jobs of the effects the way the runtime does, and applies each event.
fn run_jobs(state: &mut AppState, effects: Vec<Effect>) {
    let mut pending = effects;
    while let Some(effect) = pending.pop() {
        match effect {
            Effect::Files(job) => {
                let kind = job.operation.kind();
                let generation = job.generation;
                let event = apiman_tui::tasks::files::execute(&job);
                let next = update(
                    state,
                    Action::Task {
                        kind,
                        generation,
                        event,
                    },
                );
                pending.extend(next.effects);
            }
            Effect::Open(job) => {
                let generation = job.generation;
                let event = execute_open(&job);
                let next = update(
                    state,
                    Action::Task {
                        kind: TaskKind::Open,
                        generation,
                        event,
                    },
                );
                pending.extend(next.effects);
            }
            _ => {}
        }
    }
}

/// Opens a request of the built-in HTTP kind, so that a save writes it.
fn http_editing(mode: &str) -> (tempfile::TempDir, AppState) {
    let (dir, collection) = collection_with(&fake::request_text_as("http", mode));
    let mut state = state_with(
        collection,
        fake::registry_for(apiman_core::protocol::ProtocolKind::HTTP),
    );
    open(&mut state, "fake.yml");
    (dir, state)
}

/// Runs the save the way the runtime does: the effect, then the write, then the event.
fn save_now(state: &mut AppState) {
    let effects = send(state, Action::Save);
    if let Some(Effect::Save(request)) = effects.first().cloned() {
        let path = open_of(state).path.clone();
        let document = open_of(state).document.clone();
        let collection = Arc::clone(&state.workspace.as_ref().unwrap().collection);
        let event = execute_save(&collection, path, document, request);
        send(
            state,
            Action::Task {
                kind: TaskKind::FileChange,
                generation: request.generation,
                event,
            },
        );
    }
}

/// Replaces the text of the selected field: the cursor goes to the end, then the text is typed.
fn set_text(state: &mut AppState, path: &str, text: &str) {
    select_field(state, path);
    send(state, Action::EditorActivate);
    send(state, Action::Text(TextEdit::End));
    for _ in 0..80 {
        send(state, Action::Text(TextEdit::Backspace));
    }
    for character in text.chars() {
        send(state, Action::Text(TextEdit::Insert(character)));
    }
    send(state, Action::TextConfirm);
}

#[test]
fn a_changed_value_changes_only_its_line_in_the_file() {
    let (dir, mut state) = http_editing("json");
    let file = dir.path().join("fake.yml");
    let before = fs::read_to_string(&file).unwrap();
    set_text(&mut state, "target", "https://changed.test");
    save_now(&mut state);
    let after = fs::read_to_string(&file).unwrap();
    let changed: Vec<(&str, &str)> = before
        .lines()
        .zip(after.lines())
        .filter(|(old, new)| old != new)
        .collect();
    assert_eq!(changed.len(), 1, "{after}");
    assert!(changed[0].1.contains("https://changed.test"));
    assert_eq!(before.lines().count(), after.lines().count());
}

#[test]
fn a_secret_field_is_saved_without_the_mask_marker() {
    let (dir, mut state) = http_editing("json");
    set_text(&mut state, "target", "https://other.test");
    save_now(&mut state);
    let text = fs::read_to_string(dir.path().join("fake.yml")).unwrap();
    assert!(text.contains("secret-token"), "{text}");
    assert!(
        !text.contains('\u{2022}'),
        "the mask is in the file:\n{text}"
    );
}

#[test]
fn a_bearer_token_with_a_variable_is_saved() {
    let (dir, mut state) = http_editing("json");
    set_text(&mut state, "token", "Bearer {{token}}");
    save_now(&mut state);
    let text = fs::read_to_string(dir.path().join("fake.yml")).unwrap();
    assert!(text.contains("Bearer {{token}}"), "{text}");
    assert_eq!(
        state.status.as_ref().map(|status| status.message.key),
        Some("tui.notice.saved")
    );
}

#[test]
fn a_paste_outside_a_text_field_changes_no_value() {
    let (_dir, mut state) = http_editing("json");
    select_field(&mut state, "target");
    let before = text_of(&state, "target");
    send(
        &mut state,
        Action::Text(TextEdit::Paste("letters".to_owned())),
    );
    assert!(open_of(&state).input.is_none());
    assert_eq!(text_of(&state, "target"), before);
}

#[test]
fn the_start_loads_no_request_and_one_selection_loads_only_it() {
    let (_dir, collection) = collection_with(&fake::request_text("json"));
    let mut state = state_with(collection, fake::registry());
    assert!(state.workspace.as_ref().unwrap().open.is_none());
    open(&mut state, "fake.yml");
    let open = open_of(&state);
    assert_eq!(open.path, PathBuf::from("fake.yml"));
}

#[test]
fn a_change_of_environment_shows_in_the_status_bar() {
    let (dir, collection) = collection_with(&fake::request_text("json"));
    fs::create_dir(dir.path().join("environments")).unwrap();
    fs::write(
        dir.path().join("environments").join("dev.yml"),
        "name: dev\n",
    )
    .unwrap();
    let mut state = state_with(collection, fake::registry());
    let effects = send(&mut state, Action::OpenEnvironment);
    run_jobs(&mut state, effects);
    // The list has no environment first, then the names. The cursor starts on no environment.
    send(&mut state, Action::DialogMove(1));
    send(&mut state, Action::DialogConfirm);
    assert_eq!(
        state.workspace.as_ref().unwrap().environment.as_deref(),
        Some("dev")
    );
    let mut screen = Screen::new(100, 24, state);
    screen.drive(Vec::new());
    assert!(screen.text().contains("dev"), "{}", screen.text());
}

#[test]
fn a_damaged_request_file_reports_the_error_and_opens_nothing() {
    let (_dir, collection) = collection_with("info: [unclosed\n");
    let mut state = state_with(collection, fake::registry());
    open(&mut state, "fake.yml");
    assert!(state.workspace.as_ref().unwrap().open.is_none());
    let status = state.status.as_ref().expect("the error is shown");
    assert!(
        status.message.key.starts_with("error."),
        "{}",
        status.message.key
    );
}
