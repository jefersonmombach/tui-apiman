//! The unsaved edits of the open request, and the action that waits for them (FR-014, FR-086,
//! FR-110, data-model "State transitions"). An action that would lose the edits opens the prompt
//! first. After "save", it continues only when the save succeeds.

use apiman_core::error::CoreError;
use apiman_engine::report::Message;

use super::action::Action;
use super::dialog::{Dialog, DialogKind};
use super::editor::OpenRequest;
use super::state::{AppState, Overlay};
use super::update::{Update, update};
use crate::log::Level;

/// True when the open request has edits that are not in its file.
pub fn edited(state: &AppState) -> bool {
    open_of(state).is_some_and(OpenRequest::modified)
}

fn open_of(state: &AppState) -> Option<&OpenRequest> {
    state.workspace.as_ref()?.open.as_ref()
}

/// Writes the text field in progress to the document. It returns `false` after an error, and the
/// text field then stays open with its text.
pub fn commit_running_edit(state: &mut AppState, result: &mut Update) -> bool {
    let editing = open_of(state).is_some_and(|open| open.input.is_some());
    if !editing {
        return true;
    }
    result.changed = true;
    match super::update::edit_field(state, |open, field, _| open.commit_input(field)) {
        Ok(()) => true,
        Err(error) => {
            show(state, &error);
            false
        }
    }
}

/// Opens the prompt when the action would lose unsaved edits, and keeps the action until the
/// answer. It returns `true` when the action must not continue now.
pub fn must_wait(state: &mut AppState, result: &mut Update, action: Action) -> bool {
    if !commit_running_edit(state, result) {
        return true;
    }
    if !edited(state) {
        return false;
    }
    state.waiting = Some(action);
    state.dialog = Some(Dialog::new(DialogKind::UnsavedEdits));
    state.overlay = Some(Overlay::Confirmation);
    result.changed = true;
    true
}

/// Continues with the action that waited for the prompt or for the save.
pub fn resume(state: &mut AppState, result: &mut Update) {
    if let Some(action) = state.waiting.take() {
        let inner = update(state, action);
        result.effects.extend(inner.effects);
        result.changed = true;
    }
}

/// Goes back to the saved content of the open request.
pub fn discard(state: &mut AppState) -> bool {
    state.token.stale = true;
    let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) else {
        return true;
    };
    match open.discard() {
        Ok(()) => true,
        Err(error) => {
            show(state, &error);
            false
        }
    }
}

fn show(state: &mut AppState, error: &CoreError) {
    state.set_status(Level::Error, Message::new(error.key(), error.args()));
}
