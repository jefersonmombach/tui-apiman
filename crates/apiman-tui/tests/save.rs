//! The save steps of the open request (data-model "State transitions", FR-064, FR-065, FR-111).
//! The fixtures use a fake protocol, and the save runs the same job as the runtime.

mod support;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::protocol::ProtocolKind;
use apiman_tui::app::{
    Action, AppState, Effect, Overlay, SaveFailure, TaskEvent, TaskKind, TextEdit, Workspace,
    update,
};
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::SaveRequest;
use apiman_tui::tasks::files::{execute_open, execute_save};
use support::fake;

/// The text of a request of the built-in HTTP kind, with the fake fields.
fn http_text(mode: &str) -> String {
    fake::request_text_as("http", mode)
}

fn collection_with(text: &str) -> (tempfile::TempDir, Collection) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
    fs::write(dir.path().join("fake.yml"), text).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    (dir, collection)
}

fn open_state(text: &str) -> (tempfile::TempDir, AppState) {
    let (dir, collection) = collection_with(text);
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry_for(ProtocolKind::HTTP));
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    let effects = update(&mut state, Action::OpenRequest(PathBuf::from("fake.yml"))).effects;
    let Effect::Open(job) = &effects[0] else {
        panic!("an open job");
    };
    let event = execute_open(job);
    update(
        &mut state,
        Action::Task {
            kind: TaskKind::Open,
            generation: job.generation,
            event,
        },
    );
    (dir, state)
}

fn open(state: &AppState) -> &apiman_tui::app::OpenRequest {
    state.workspace.as_ref().unwrap().open.as_ref().unwrap()
}

fn select(state: &mut AppState, path: &str) {
    let tabs = fake::tabs();
    let editor = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
    editor.field = editor
        .visible_fields(&tabs)
        .iter()
        .position(|field| field.payload_path == path)
        .unwrap();
}

/// Replaces the text of the selected field with a new text.
fn type_value(state: &mut AppState, text: &str) {
    update(state, Action::EditorActivate);
    for _ in 0..60 {
        update(state, Action::Text(TextEdit::Backspace));
    }
    for character in text.chars() {
        update(state, Action::Text(TextEdit::Insert(character)));
    }
    update(state, Action::TextConfirm);
}

/// Runs the save the way the runtime does, and applies the event.
fn save(state: &mut AppState, path: &str) {
    let result = update(state, Action::Save);
    let Some(Effect::Save(request)) = result.effects.first().cloned() else {
        panic!("a save effect");
    };
    run_save(state, path, request);
}

fn run_save(state: &mut AppState, path: &str, request: SaveRequest) {
    let document = open(state).document.clone();
    let event = execute_save(PathBuf::from(path), document, request.options);
    let kind = TaskKind::FileChange;
    update(
        state,
        Action::Task {
            kind,
            generation: request.generation,
            event,
        },
    );
}

fn effects_of_save(state: &mut AppState) -> Vec<Effect> {
    update(state, Action::Save).effects
}

#[test]
fn a_save_writes_the_file_and_the_editor_is_no_longer_modified() {
    let (dir, mut state) = open_state(&http_text("json"));
    select(&mut state, "target");
    type_value(&mut state, "https://changed.test");
    assert!(open(&state).modified());
    save(&mut state, "fake.yml");
    assert!(!open(&state).modified());
    let text = fs::read_to_string(dir.path().join("fake.yml")).unwrap();
    assert!(text.contains("https://changed.test"), "{text}");
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.saved"
    );
}

#[test]
fn a_new_literal_secret_stops_the_save_and_keeps_the_edits() {
    let (dir, mut state) = open_state(&http_text("json"));
    select(&mut state, "token");
    type_value(&mut state, "plain-new-secret");
    let effects = effects_of_save(&mut state);
    assert!(effects.is_empty());
    let status = state.status.as_ref().unwrap();
    assert_eq!(status.message.key, "tui.error.secret_literal");
    assert!(open(&state).modified(), "the edits stay");
    assert!(
        fs::read_to_string(dir.path().join("fake.yml"))
            .unwrap()
            .contains("secret-token")
    );
}

#[test]
fn a_variable_name_is_not_a_literal_secret() {
    let (_dir, mut state) = open_state(&http_text("json"));
    select(&mut state, "token");
    type_value(&mut state, "{{api_token}}");
    assert!(matches!(
        effects_of_save(&mut state).as_slice(),
        [Effect::Save(_)]
    ));
}

#[test]
fn a_literal_secret_already_in_the_file_does_not_block_other_saves() {
    let (_dir, mut state) = open_state(&http_text("json"));
    select(&mut state, "target");
    type_value(&mut state, "https://other.test");
    assert!(matches!(
        effects_of_save(&mut state).as_slice(),
        [Effect::Save(_)]
    ));
}

#[test]
fn a_save_without_changes_says_so_and_writes_nothing() {
    let (_dir, mut state) = open_state(&http_text("json"));
    assert!(effects_of_save(&mut state).is_empty());
    assert_eq!(
        state.status.as_ref().unwrap().message.key,
        "tui.notice.unchanged"
    );
}

#[test]
fn a_file_that_changed_on_disk_opens_the_reload_overwrite_dialog() {
    let (dir, mut state) = open_state(&http_text("json"));
    select(&mut state, "target");
    type_value(&mut state, "https://mine.test");
    // Another program changes the file after it was read.
    fs::write(dir.path().join("fake.yml"), http_text("text")).unwrap();
    let request = match effects_of_save(&mut state).as_slice() {
        [Effect::Save(request)] => request.clone(),
        other => panic!("{other:?}"),
    };
    let document = open(&state).document.clone();
    let event = execute_save(PathBuf::from("fake.yml"), document, request.options);
    assert!(matches!(
        event,
        TaskEvent::SaveFailed(SaveFailure::Conflict)
    ));
    update(
        &mut state,
        Action::Task {
            kind: TaskKind::FileChange,
            generation: request.generation,
            event,
        },
    );
    assert_eq!(
        state.dialog.as_ref().map(|d| d.kind),
        Some(apiman_tui::app::DialogKind::FileChanged)
    );

    // Overwrite is the second choice, so the dialog moves to it and the save runs again.
    update(&mut state, Action::DialogMove(-1));
    let result = update(&mut state, Action::DialogConfirm);
    let [Effect::Save(again)] = result.effects.as_slice() else {
        panic!("a second save");
    };
    assert!(again.options.allow_overwrite);
    assert!(!again.options.allow_comment_loss);
}

#[test]
fn a_save_that_deletes_comments_asks_first() {
    let commented = http_text("json").replace("  mode: json", "  mode: json # keep");
    let (dir, mut state) = open_state(&commented);
    select(&mut state, "target");
    type_value(&mut state, "https://c.test");
    let request = match effects_of_save(&mut state).as_slice() {
        [Effect::Save(request)] => request.clone(),
        other => panic!("{other:?}"),
    };
    let event = execute_save(
        PathBuf::from("fake.yml"),
        open(&state).document.clone(),
        request.options,
    );
    assert!(matches!(
        event,
        TaskEvent::SaveFailed(SaveFailure::CommentLoss)
    ));
    update(
        &mut state,
        Action::Task {
            kind: TaskKind::FileChange,
            generation: request.generation,
            event,
        },
    );
    assert_eq!(
        state.dialog.as_ref().map(|d| d.kind),
        Some(apiman_tui::app::DialogKind::SaveDeletesComments)
    );
    assert_eq!(state.overlay, Some(Overlay::Confirmation));
    // Cancel is the safe selection, so the user moves to Continue before the save runs again.
    update(&mut state, Action::DialogMove(-1));
    let result = update(&mut state, Action::DialogConfirm);
    let [Effect::Save(again)] = result.effects.as_slice() else {
        panic!("a save with the permission");
    };
    assert!(again.options.allow_comment_loss);
    assert!(
        fs::read_to_string(dir.path().join("fake.yml"))
            .unwrap()
            .contains("# keep")
    );
}
