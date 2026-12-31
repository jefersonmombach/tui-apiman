//! The reload of the collection and the change of the folder (FR-066, FR-072). The fixtures use
//! the built-in HTTP kind, because a save writes only those.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::protocol::ProtocolKind;
use apiman_tui::app::{
    Action, AppState, DialogKind, Effect, TaskKind, TextEdit, Workspace, update,
};
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::files::{execute, execute_open};
use support::fake;

fn http_text(mode: &str) -> String {
    fake::request_text_as("http", mode)
}

fn write_collection(dir: &Path, request: &str) {
    fs::write(dir.join("opencollection.yml"), "info:\n  name: C\n").unwrap();
    fs::write(dir.join("fake.yml"), request).unwrap();
}

fn state_for(dir: &Path) -> AppState {
    let collection = Collection::scan(dir, &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry_for(ProtocolKind::HTTP));
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// Runs the effects the way the runtime does, until no job is left. Each event is applied.
fn run_jobs(state: &mut AppState, effects: Vec<Effect>) {
    let mut pending = effects;
    while let Some(effect) = pending.pop() {
        match effect {
            Effect::Files(job) => {
                let kind = job.operation.kind();
                let generation = job.generation;
                let event = execute(&job);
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

fn open_request(state: &mut AppState, path: &str) {
    let effects = update(state, Action::OpenRequest(PathBuf::from(path))).effects;
    run_jobs(state, effects);
}

fn editor(state: &AppState) -> &apiman_tui::app::OpenRequest {
    state.workspace.as_ref().unwrap().open.as_ref().unwrap()
}

#[test]
fn a_reload_reads_an_unmodified_request_again() {
    let dir = tempfile::tempdir().unwrap();
    write_collection(dir.path(), &http_text("json"));
    let mut state = state_for(dir.path());
    open_request(&mut state, "fake.yml");
    fs::write(dir.path().join("fake.yml"), http_text("text")).unwrap();
    let effects = update(&mut state, Action::Reload).effects;
    run_jobs(&mut state, effects);
    assert!(!editor(&state).modified());
    assert_eq!(editor(&state).path, PathBuf::from("fake.yml"));
}

#[test]
fn a_reload_keeps_the_unsaved_edits() {
    let dir = tempfile::tempdir().unwrap();
    write_collection(dir.path(), &http_text("json"));
    let mut state = state_for(dir.path());
    open_request(&mut state, "fake.yml");
    // Move to the target field and change it.
    let tabs = fake::tabs();
    {
        let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
        open.field = open
            .visible_fields(&tabs)
            .iter()
            .position(|field| field.payload_path == "target")
            .unwrap();
    }
    update(&mut state, Action::EditorActivate);
    update(&mut state, Action::Text(TextEdit::Insert('x')));
    update(&mut state, Action::TextConfirm);
    assert!(editor(&state).modified());
    let effects = update(&mut state, Action::Reload).effects;
    run_jobs(&mut state, effects);
    assert!(editor(&state).modified(), "the edits stay after a reload");
}

#[test]
fn a_removed_request_gives_a_warning_and_keeps_the_edits() {
    let dir = tempfile::tempdir().unwrap();
    write_collection(dir.path(), &http_text("json"));
    let mut state = state_for(dir.path());
    open_request(&mut state, "fake.yml");
    fs::remove_file(dir.path().join("fake.yml")).unwrap();
    let effects = update(&mut state, Action::Reload).effects;
    run_jobs(&mut state, effects);
    let status = state.status.as_ref().expect("a warning");
    assert_eq!(status.message.key, "tui.warning.request_missing");
    assert!(state.workspace.as_ref().unwrap().open.is_some());
}

#[test]
fn a_reload_keeps_the_selection_by_path() {
    let dir = tempfile::tempdir().unwrap();
    write_collection(dir.path(), &http_text("json"));
    let mut state = state_for(dir.path());
    fs::write(dir.path().join("other.yml"), http_text("text")).unwrap();
    let effects = update(&mut state, Action::Reload).effects;
    run_jobs(&mut state, effects);
    let rows = &state.workspace.as_ref().unwrap().tree.rows;
    assert!(rows.iter().any(|row| row.path == Path::new("other.yml")));
    assert!(
        state
            .workspace
            .as_ref()
            .unwrap()
            .tree
            .selected_row()
            .is_some()
    );
}

#[test]
fn a_change_to_another_folder_resets_the_workspace() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    write_collection(first.path(), &http_text("json"));
    write_collection(second.path(), &http_text("text"));
    let mut state = state_for(first.path());
    open_request(&mut state, "fake.yml");
    assert!(state.workspace.as_ref().unwrap().open.is_some());

    update(&mut state, Action::OpenCollection);
    assert!(state.path_input.is_some());
    // The prompt starts with the current folder. Clear it and type the new one.
    for _ in 0..400 {
        update(&mut state, Action::Text(TextEdit::Backspace));
    }
    for character in second.path().display().to_string().chars() {
        update(&mut state, Action::Text(TextEdit::Insert(character)));
    }
    let effects = update(&mut state, Action::TextConfirm).effects;
    run_jobs(&mut state, effects);

    let workspace = state.workspace.as_ref().unwrap();
    // The temporary directory of macOS is a link.
    assert_eq!(
        workspace.collection.root(),
        second.path().canonicalize().unwrap()
    );
    assert!(
        workspace.open.is_none(),
        "no request of the old folder stays open"
    );
    assert!(state.path_input.is_none());
}

#[test]
fn unsaved_edits_block_the_change_of_folder() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    write_collection(first.path(), &http_text("json"));
    write_collection(second.path(), &http_text("text"));
    let mut state = state_for(first.path());
    open_request(&mut state, "fake.yml");
    let tabs = fake::tabs();
    {
        let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
        open.field = open
            .visible_fields(&tabs)
            .iter()
            .position(|field| field.payload_path == "target")
            .unwrap();
    }
    update(&mut state, Action::EditorActivate);
    update(&mut state, Action::Text(TextEdit::Insert('y')));
    update(&mut state, Action::TextConfirm);

    update(&mut state, Action::OpenCollection);
    for character in second.path().display().to_string().chars() {
        update(&mut state, Action::Text(TextEdit::Insert(character)));
    }
    let result = update(&mut state, Action::TextConfirm);
    assert!(result.effects.is_empty(), "the prompt comes first");
    assert_eq!(
        state.dialog.as_ref().map(|dialog| dialog.kind),
        Some(DialogKind::UnsavedEdits)
    );
    assert_eq!(
        state.workspace.as_ref().unwrap().collection.root(),
        first.path().canonicalize().unwrap()
    );
}
