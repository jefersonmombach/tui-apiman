//! The reload of the open collection and the change of the collection (FR-066, FR-072).
//! Both are pure state steps: the file work runs in a job, and its result comes back as an action.

use std::path::PathBuf;

use apiman_engine::report::Message;

use super::action::Action;
use super::state::{AppState, Overlay, Workspace};
use super::update;
use super::update::Update;
use crate::input::text_input::TextInput;
use crate::tasks::Operation;

/// Opens the prompt for the folder of another collection. It starts with the current folder.
pub fn open_prompt(state: &mut AppState) {
    if state.busy {
        state.set_status(
            crate::log::Level::Warning,
            Message::new("tui.error.busy", Vec::new()),
        );
        return;
    }
    let Some(workspace) = state.workspace.as_ref() else {
        return;
    };
    let root = workspace.collection.root().display().to_string();
    state.path_input = Some(TextInput::with_text(&root, true, false));
    state.overlay = Some(Overlay::PathInput);
}

/// Scans the folder that the prompt names. Unsaved edits block the change (FR-066).
pub fn change_collection(state: &mut AppState, result: &mut Update) {
    let Some(input) = state.path_input.take() else {
        return;
    };
    state.overlay = None;
    result.changed = true;
    if state.busy {
        state.set_status(
            crate::log::Level::Warning,
            Message::new("tui.error.busy", Vec::new()),
        );
        return;
    }
    let edited = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .is_some_and(|open| open.modified());
    if edited {
        state.set_status(
            crate::log::Level::Error,
            Message::new("tui.error.unsaved_edits", Vec::new()),
        );
        return;
    }
    let path = PathBuf::from(input.text().trim());
    let inner = update(state, Action::Files(Operation::ChangeCollection { path }));
    result.effects.extend(inner.effects);
}

/// Handles the scan that ends a reload or a change. A new root gets a new tree and no request
/// is open. The same root keeps the tree, and an unmodified request is read again. An edited
/// request stays, and a file that was removed gives a warning.
pub fn after_scan(state: &mut AppState, result: &mut Update, previous_root: Option<PathBuf>) {
    let Some(workspace) = state.workspace.as_ref() else {
        return;
    };
    let new_root = workspace.collection.root().to_path_buf();
    let root_changed = previous_root.as_deref() != Some(new_root.as_path());
    if root_changed {
        if let Some(workspace) = state.workspace.take() {
            state.workspace = Some(Workspace::new(workspace.collection, workspace.environment));
        }
        return;
    }
    let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref()) else {
        return;
    };
    let path = open.path.clone();
    let edited = open.modified();
    let exists = path_in_index(state.workspace.as_ref().unwrap().collection.items(), &path);
    if !exists {
        state.set_status(
            crate::log::Level::Warning,
            Message::new(
                "tui.warning.request_missing",
                vec![("path", path.display().to_string())],
            ),
        );
        result.changed = true;
        return;
    }
    if !edited {
        let inner = update(state, Action::OpenRequest(path));
        result.effects.extend(inner.effects);
    }
}

/// True when an item of the index has this relative path.
fn path_in_index(items: &[apiman_core::collection::IndexItem], path: &std::path::Path) -> bool {
    items
        .iter()
        .any(|item| item.path.as_path() == path || path_in_index(&item.children, path))
}

/// The root of the open collection, so a scan can tell a reload from a change.
pub fn root_of(state: &AppState) -> Option<PathBuf> {
    state
        .workspace
        .as_ref()
        .map(|workspace| workspace.collection.root().to_path_buf())
}
