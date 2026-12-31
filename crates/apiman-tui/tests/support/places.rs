//! The places of the workspace: each panel, dialog, overlay, and text field with its own keys.

use std::fs;
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_tui::app::{
    Action, AppState, Dialog, DialogKind, Effect, Focus, Overlay, TaskKind, Workspace, update,
};
use apiman_tui::input::keys::Command;
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::files::execute_open;

use super::fake;

/// A collection with these requests of the fake protocol: the file name and the mode.
pub fn requests(files: &[(&str, &str)]) -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    fs::write(
        dir.path().join("opencollection.yml"),
        "info:\n  name: Live\n",
    )
    .unwrap();
    for (name, mode) in files {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, fake::request_text(mode)).unwrap();
    }
    let state = scanned(dir.path());
    (dir, state)
}

/// The state of a workspace that has read the collection in the directory.
pub fn scanned(dir: &std::path::Path) -> AppState {
    let collection = Collection::scan(dir, &PathAccess::default()).unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(fake::registry());
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    state
}

/// A collection with one request and one folder.
pub fn state() -> (tempfile::TempDir, AppState) {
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

pub fn open(state: &mut AppState) {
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

/// A click on the row of a field.
pub fn click_field(field: usize) -> Action {
    Action::EditorClick {
        field,
        entry: None,
        part: apiman_tui::app::EntryPart::Value,
    }
}

/// The states of the workspace that have their own hints.
pub fn places() -> Vec<(&'static str, tempfile::TempDir, AppState)> {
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
        update(state, click_field(1));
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
    add("choices", &|state| {
        open(state);
        update(state, Action::TabMove(1));
        update(state, Action::EditorActivate);
        assert_eq!(state.overlay, Some(Overlay::ChoiceList));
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
    add("folder without a collection file", &|state| {
        let root = state
            .workspace
            .as_ref()
            .unwrap()
            .collection
            .root()
            .to_path_buf();
        fs::remove_file(root.join("opencollection.yml")).unwrap();
        *state = scanned(&root);
    });
    add("new collection", &|state| {
        update(state, Action::NewCollection);
        assert_eq!(state.overlay, Some(Overlay::NameInput));
    });
    add("help", &|state| state.overlay = Some(Overlay::Help));
    add("log", &|state| state.overlay = Some(Overlay::LogViewer));
    add("preferences", &|state| {
        update(state, Command::OpenPreferences.action());
        assert_eq!(state.overlay, Some(Overlay::Preferences));
    });
    add("preference choices", &|state| {
        update(state, Command::OpenPreferences.action());
        update(state, Command::FormChange.action());
        assert_eq!(state.overlay, Some(Overlay::ChoiceList));
    });
    places
}
