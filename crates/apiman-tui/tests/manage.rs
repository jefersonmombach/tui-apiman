//! Create, rename, and delete of the items in the tree (FR-014, FR-095 to FR-098). The fixtures
//! use the built-in HTTP kind, because a save writes only those.

mod support;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::protocol::ProtocolKind;
use apiman_tui::app::{
    Action, AppState, Effect, Focus, Overlay, TaskKind, TextEdit, Workspace, update,
};
use apiman_tui::input::Input;
use apiman_tui::input::text_input::TextInput;
use apiman_tui::preferences::Preferences;
use apiman_tui::runtime::action_for;
use apiman_tui::tasks::files::{execute, execute_open};
use crossterm::event::{KeyCode, KeyModifiers};
use support::fake;

fn http_text(mode: &str) -> String {
    fake::request_text_as("http", mode)
}

/// A collection with one request `fake.yml`, and the tree on that request.
fn setup() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: M\n").unwrap();
    fs::write(dir.path().join("fake.yml"), http_text("json")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry_for(ProtocolKind::HTTP));
    state.focus = Focus::Tree;
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    select(&mut state, "fake.yml");
    (dir, state)
}

fn select(state: &mut AppState, path: &str) {
    let workspace = state.workspace.as_mut().unwrap();
    workspace.tree.selected = Some(PathBuf::from(path));
}

/// Runs the effects the way the runtime does, until no job is left.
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

/// Types the text into the prompt that is open, after clearing its current text.
fn type_name(state: &mut AppState, text: &str) {
    for _ in 0..80 {
        update(state, Action::Text(TextEdit::Backspace));
    }
    for character in text.chars() {
        update(state, Action::Text(TextEdit::Insert(character)));
    }
}

fn act(state: &mut AppState, action: Action) {
    let effects = update(state, action).effects;
    run_jobs(state, effects);
}

fn status_key(state: &AppState) -> &str {
    state.status.as_ref().expect("a status").message.key
}

#[test]
fn a_new_request_is_created_and_opened() {
    let (dir, mut state) = setup();
    act(&mut state, Action::NewRequest);
    type_name(&mut state, "second");
    act(&mut state, Action::TextConfirm);
    assert!(dir.path().join("second.yml").is_file());
    assert_eq!(status_key(&state), "tui.notice.created");
    assert!(state.overlay.is_none());
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.path, PathBuf::from("second.yml"));
}

#[test]
fn a_new_request_name_error_keeps_the_prompt_open() {
    let (dir, mut state) = setup();
    act(&mut state, Action::NewRequest);
    type_name(&mut state, "..");
    act(&mut state, Action::TextConfirm);
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::NameInput));
    assert_eq!(status_key(&state), "error.file.invalid_name");
    assert!(
        fs::read_dir(dir.path()).unwrap().count() == 2,
        "no file is created"
    );
}

#[test]
fn a_name_in_use_keeps_the_prompt_with_the_typed_name() {
    let (_dir, mut state) = setup();
    act(&mut state, Action::NewRequest);
    type_name(&mut state, "fake");
    act(&mut state, Action::TextConfirm);
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::NameInput));
    assert_eq!(status_key(&state), "error.file.name_in_use");
    let draft = state
        .name_draft
        .as_ref()
        .expect("the prompt keeps its draft");
    assert_eq!(draft.input.text(), "fake");
    assert!(!draft.pending);
}

#[test]
fn cancelling_the_new_request_creates_no_file() {
    let (dir, mut state) = setup();
    act(&mut state, Action::NewRequest);
    type_name(&mut state, "never");
    update(&mut state, Action::CloseOverlay);
    assert!(state.overlay.is_none());
    assert!(!dir.path().join("never.yml").exists());
}

#[test]
fn a_new_folder_is_created_and_selected() {
    let (dir, mut state) = setup();
    act(&mut state, Action::NewFolder);
    type_name(&mut state, "group");
    act(&mut state, Action::TextConfirm);
    assert!(dir.path().join("group").is_dir());
    let workspace = state.workspace.as_ref().unwrap();
    assert_eq!(workspace.tree.selected, Some(PathBuf::from("group")));
}

#[test]
fn a_rename_keeps_the_unsaved_edits_of_the_open_request() {
    let (dir, mut state) = setup();
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    {
        let tabs = fake::tabs();
        let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
        open.field = open
            .visible_fields(&tabs)
            .iter()
            .position(|field| field.payload_path == "target")
            .unwrap();
    }
    update(&mut state, Action::EditorActivate);
    update(&mut state, Action::Text(TextEdit::Insert('!')));
    update(&mut state, Action::TextConfirm);
    assert!(
        state
            .workspace
            .as_ref()
            .unwrap()
            .open
            .as_ref()
            .unwrap()
            .modified()
    );

    act(&mut state, Action::RenameItem);
    type_name(&mut state, "renamed");
    act(&mut state, Action::TextConfirm);

    assert!(dir.path().join("renamed.yml").is_file());
    assert!(!dir.path().join("fake.yml").exists());
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.path, PathBuf::from("renamed.yml"));
    assert!(open.modified(), "the edits stay");
    assert!(open.document.field("target").is_some());
}

#[test]
fn a_rename_of_an_unmodified_request_opens_the_new_file() {
    let (dir, mut state) = setup();
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    act(&mut state, Action::RenameItem);
    type_name(&mut state, "moved");
    act(&mut state, Action::TextConfirm);
    assert!(dir.path().join("moved.yml").is_file());
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.path, PathBuf::from("moved.yml"));
    assert!(!open.modified());
}

#[test]
fn a_delete_counts_the_items_and_removes_them_after_the_confirmation() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("opencollection.yml"), "info:\n  name: M\n").unwrap();
    fs::create_dir(dir.path().join("group")).unwrap();
    fs::write(
        dir.path().join("group").join("folder.yml"),
        "info:\n  name: G\n",
    )
    .unwrap();
    fs::write(dir.path().join("group").join("one.yml"), http_text("json")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry_for(ProtocolKind::HTTP));
    state.focus = Focus::Tree;
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    select(&mut state, "group");

    update(&mut state, Action::DeleteItem);
    let dialog = state.dialog.as_ref().expect("the delete dialog");
    assert_eq!(dialog.detail.len(), 1);
    assert_eq!(dialog.detail[0].key, "tui.dialog.delete.counts");
    assert!(
        dialog.detail[0]
            .args
            .iter()
            .any(|(name, value)| *name == "requests" && value == "1")
    );
    assert!(
        dir.path().join("group").exists(),
        "nothing is deleted before the confirmation"
    );

    // Cancel is the first choice of this dialog, so the delete moves to Delete first.
    update(&mut state, Action::DialogMove(-1));
    act(&mut state, Action::DialogConfirm);
    assert!(!dir.path().join("group").exists());
    assert_eq!(status_key(&state), "tui.notice.deleted");
}

#[test]
fn a_delete_warns_about_unsaved_edits_and_closes_the_request() {
    let (dir, mut state) = setup();
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    {
        let tabs = fake::tabs();
        let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
        open.field = open
            .visible_fields(&tabs)
            .iter()
            .position(|field| field.payload_path == "target")
            .unwrap();
    }
    update(&mut state, Action::EditorActivate);
    update(&mut state, Action::Text(TextEdit::Insert('?')));
    update(&mut state, Action::TextConfirm);

    update(&mut state, Action::DeleteItem);
    let dialog = state.dialog.as_ref().unwrap();
    assert!(
        dialog
            .detail
            .iter()
            .any(|m| m.key == "tui.dialog.delete.edits")
    );

    update(&mut state, Action::DialogMove(-1));
    act(&mut state, Action::DialogConfirm);
    assert!(!dir.path().join("fake.yml").exists());
    assert!(state.workspace.as_ref().unwrap().open.is_none());
}

#[test]
fn escape_on_the_delete_dialog_deletes_nothing() {
    let (dir, mut state) = setup();
    update(&mut state, Action::DeleteItem);
    update(&mut state, Action::CloseOverlay);
    assert!(state.pending_delete.is_none());
    assert!(dir.path().join("fake.yml").exists());
}

#[test]
fn the_keys_of_the_tree_start_the_actions() {
    let (_dir, state) = setup();
    let key = |code, modifiers| action_for(&Input::Key(code, modifiers), &state);
    assert!(matches!(
        key(KeyCode::Char('a'), KeyModifiers::NONE),
        Some(Action::NewRequest)
    ));
    assert!(matches!(
        key(KeyCode::Char('A'), KeyModifiers::SHIFT),
        Some(Action::NewFolder)
    ));
    assert!(matches!(
        key(KeyCode::F(2), KeyModifiers::NONE),
        Some(Action::RenameItem)
    ));
    assert!(matches!(
        key(KeyCode::Char('d'), KeyModifiers::NONE),
        Some(Action::DeleteItem)
    ));
}

#[test]
fn a_name_prompt_takes_the_typed_keys_before_the_tree_keys() {
    let (_dir, mut state) = setup();
    update(&mut state, Action::NewRequest);
    let key = |code, modifiers| action_for(&Input::Key(code, modifiers), &state);
    // The letter `d` is a text, not the delete, while the prompt is open.
    assert!(matches!(
        key(KeyCode::Char('d'), KeyModifiers::NONE),
        Some(Action::Text(_))
    ));
    assert!(matches!(
        key(KeyCode::Enter, KeyModifiers::NONE),
        Some(Action::TextConfirm)
    ));
}

/// Changes the target of the open request, without a save.
fn edit_target(state: &mut AppState) {
    {
        let tabs = fake::tabs();
        let open = state.workspace.as_mut().unwrap().open.as_mut().unwrap();
        open.field = open
            .visible_fields(&tabs)
            .iter()
            .position(|field| field.payload_path == "target")
            .unwrap();
    }
    update(state, Action::EditorActivate);
    update(state, Action::Text(TextEdit::Insert('#')));
    update(state, Action::TextConfirm);
}

#[test]
fn a_create_with_unsaved_edits_opens_the_prompt_before_the_name() {
    let (dir, mut state) = setup();
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    edit_target(&mut state);
    select(&mut state, "fake.yml");

    act(&mut state, Action::NewRequest);
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::Confirmation));
    act(&mut state, Action::CloseOverlay);
    assert!(state.name_draft.is_none(), "a cancel changes nothing");
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert!(open.modified(), "the edits stay");

    // After Discard, the name prompt comes.
    act(&mut state, Action::NewRequest);
    act(&mut state, Action::DialogChoose(1));
    assert_eq!(state.overlay, Some(apiman_tui::app::Overlay::NameInput));
    type_name(&mut state, "fresh");
    act(&mut state, Action::TextConfirm);
    assert!(dir.path().join("fresh.yml").is_file());
}

#[test]
fn a_create_without_a_collection_says_so() {
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    update(&mut state, Action::NewRequest);
    let status = state.status.expect("a notice is shown");
    assert_eq!(status.message.key, "tui.error.create_without_collection");
    assert!(
        state.name_draft.is_none(),
        "no prompt opens without a collection"
    );
}

/// The text of the open prompt.
fn typed(state: &AppState) -> String {
    state.name_draft.as_ref().expect("a prompt").input.text()
}

fn root(state: &AppState) -> &Path {
    state.workspace.as_ref().unwrap().collection.root()
}

#[test]
fn a_new_collection_is_created_next_to_the_open_one_and_opened() {
    let base = tempfile::tempdir().unwrap();
    let base = base.path().canonicalize().unwrap();
    let old = base.join("old");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("opencollection.yml"), "info:\n  name: Old\n").unwrap();
    fs::write(old.join("fake.yml"), http_text("json")).unwrap();
    let mut state = support::places::scanned(&old);
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    state.focus = Focus::Response;

    act(&mut state, Action::NewCollection);
    assert_eq!(typed(&state), base.join("").display().to_string());
    for character in "My API".chars() {
        update(&mut state, Action::Text(TextEdit::Insert(character)));
    }
    act(&mut state, Action::TextConfirm);

    let text = fs::read_to_string(base.join("My API/opencollection.yml")).unwrap();
    assert_eq!(text, "opencollection: 1.0.0\n\ninfo:\n  name: My API\n");
    assert_eq!(root(&state), base.join("My API"));
    let workspace = state.workspace.as_ref().unwrap();
    assert_eq!(workspace.collection.name(), "My API");
    assert!(workspace.open.is_none());
    assert_eq!((state.overlay, state.focus), (None, Focus::Tree));
    assert_eq!(status_key(&state), "tui.notice.collection_created");
}

#[test]
fn an_open_folder_without_a_collection_file_becomes_a_collection() {
    let (dir, mut state) = setup();
    let _ = fs::remove_file(dir.path().join("opencollection.yml"));
    act(&mut state, Action::Reload);
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    let before = fs::read(dir.path().join("fake.yml")).unwrap();

    act(&mut state, Action::NewCollection);
    assert_eq!(PathBuf::from(typed(&state)), root(&state));
    act(&mut state, Action::TextConfirm);
    assert!(dir.path().join("opencollection.yml").is_file());
    let workspace = state.workspace.as_ref().unwrap();
    assert!(workspace.collection.has_file());
    assert!(workspace.open.is_some(), "the open request stays");
    assert_eq!(fs::read(dir.path().join("fake.yml")).unwrap(), before);
}

#[test]
fn a_collection_that_cannot_be_created_keeps_the_prompt_and_the_open_collection() {
    let base = tempfile::tempdir().unwrap();
    let base = base.path().canonicalize().unwrap();
    let file = base.join("opencollection.yml");
    fs::write(&file, "info:\n  name: Kept\n").unwrap();
    let mut state = support::places::scanned(&base);
    for (path, key) in [
        (base.display().to_string(), "error.file.name_in_use"),
        (
            base.join("no/such").display().to_string(),
            "error.file.not_found",
        ),
        (file.display().to_string(), "error.io"),
        ("/".to_owned(), "error.file.invalid_name"),
        ("  ".to_owned(), "error.file.invalid_name"),
    ] {
        act(&mut state, Action::NewCollection);
        state.name_draft.as_mut().unwrap().input = TextInput::with_text(&path, true, false);
        act(&mut state, Action::TextConfirm);
        assert_eq!(status_key(&state), key, "{path}");
        assert_eq!(state.overlay, Some(Overlay::NameInput), "{path}");
        assert_eq!(typed(&state), path);
        assert_eq!(root(&state), base);
        assert!(!state.busy);
        update(&mut state, Action::CloseOverlay);
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), "info:\n  name: Kept\n");
    assert_eq!(fs::read_dir(&base).unwrap().count(), 1);
}

#[test]
fn a_new_collection_also_starts_without_an_open_one_and_waits_for_unsaved_edits() {
    let base = tempfile::tempdir().unwrap();
    let mut state = AppState::new(Preferences::default());
    act(&mut state, Action::NewCollection);
    let path = base.path().join("first").display().to_string();
    state.name_draft.as_mut().unwrap().input = TextInput::with_text(&path, true, false);
    act(&mut state, Action::TextConfirm);
    assert_eq!(state.workspace.as_ref().unwrap().collection.name(), "first");

    let (_dir, mut state) = setup();
    act(&mut state, Action::OpenRequest(PathBuf::from("fake.yml")));
    edit_target(&mut state);
    act(&mut state, Action::NewCollection);
    assert_eq!(state.overlay, Some(Overlay::Confirmation));
    assert!(state.name_draft.is_none());
}

/// A collection with only folders at its root.
fn only_folders() -> (tempfile::TempDir, AppState) {
    let (dir, mut state) = setup();
    fs::remove_file(dir.path().join("fake.yml")).unwrap();
    for folder in ["orders", "users"] {
        fs::create_dir(dir.path().join(folder)).unwrap();
    }
    fs::write(dir.path().join("users/a.yml"), http_text("json")).unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    (dir, state)
}

fn create(state: &mut AppState, action: Action, name: &str) {
    act(state, action);
    type_name(state, name);
    act(state, Action::TextConfirm);
    assert_eq!(status_key(state), "tui.notice.created");
}

/// FR-095 and FR-096: the root gets new items also when it contains only folders.
#[test]
fn the_root_of_a_collection_with_only_folders_gets_new_items() {
    let (dir, mut state) = only_folders();
    let tree = &state.workspace.as_ref().unwrap().tree;
    assert!(tree.selected_row().unwrap().is_root());
    create(&mut state, Action::NewFolder, "admin");
    assert!(dir.path().join("admin").is_dir());
    // The new folder is selected now. The first row is the root again.
    update(&mut state, Action::TreeHome);
    create(&mut state, Action::NewRequest, "first");
    assert!(dir.path().join("first.yml").is_file());
    // A selected folder still gets its own items.
    select(&mut state, "users");
    create(&mut state, Action::NewRequest, "second");
    assert!(dir.path().join("users/second.yml").is_file());
    // The new request replaces the open one.
    let open = state.workspace.as_ref().unwrap().open.as_ref().unwrap();
    assert_eq!(open.path, Path::new("users/second.yml"));
}

/// The root is not an item. A delete or a rename of it must not touch the collection.
#[test]
fn the_root_cannot_be_renamed_or_deleted() {
    let (dir, mut state) = only_folders();
    for action in [Action::DeleteItem, Action::RenameItem] {
        act(&mut state, action);
        assert_eq!(status_key(&state), "tui.notice.root_selected");
        assert!(state.overlay.is_none() && state.pending_delete.is_none());
        state.status = None;
    }
    assert!(dir.path().join("users/a.yml").is_file());
}

#[test]
fn the_row_of_the_root_shows_the_name_of_the_collection() {
    let (_dir, state) = only_folders();
    let mut screen = support::Screen::new(80, 24, state);
    screen.drive(Vec::new());
    let text = screen.text();
    assert!(text.contains("│▾ M ") || text.contains("║▾ M "), "{text}");
    assert!(text.contains("  ▸ users"), "{text}");
}
