//! The update function. It is the only place where the state changes (R3).

use apiman_engine::report::Message;

use super::action::{Action, Effect, SaveFailure, TaskEvent, TextEdit};
use super::choices;
use super::collection;
use super::dialog::{Choice, Dialog, DialogKind};
use super::document::OpenDocument;
use super::editor::{EntryPart, OpenRequest, visible_fields};
use super::edits;
use super::manage;
use super::save::{is_secret_entry, literal_secret};
use super::sign_in;
use super::state::{AppState, CommentLoss, Focus, Overlay, TaskKind, ViewRows, Work, Workspace};
use super::token::{self, TokenButton};
use crate::external_editor::{self, ExternalEdit};
use crate::input::text_input::TextInput;
use crate::log::Level;
use crate::preferences::FORM_ROWS;
use crate::tasks::{FileJob, OpenJob, Operation, SaveRequest};
use apiman_core::collection::{ItemKind, WriteOptions};
use apiman_core::error::CoreError;
use apiman_core::protocol::{FieldDescriptor, FieldKind};
use std::sync::Arc;

/// The result of one update: the effects for the runtime, and whether a new frame is needed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub effects: Vec<Effect>,
    /// True when the screen shows something different now.
    pub changed: bool,
}

/// Applies one action to the state. It does no input, no output, and no waiting.
pub fn update(state: &mut AppState, action: Action) -> Update {
    let mut result = apply_action(state, action);
    sync_reveal(state);
    result.changed |= token::sync(state);
    result.changed |= sign_in::sync(state);
    result
}

/// The reveal ends when another request is open, so a secret is never shown for another item.
fn sync_reveal(state: &mut AppState) {
    let open = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .map(|open| open.path.clone());
    if state.revealed.is_some() && state.revealed != open {
        state.revealed = None;
    }
}

fn apply_action(state: &mut AppState, action: Action) -> Update {
    let mut result = Update::default();
    if sign_in::apply(state, &mut result, &action) {
        return result;
    }
    match action {
        // The prompt for unsaved edits comes first, and then the one for the Git action.
        Action::Quit if edits::must_wait(state, &mut result, Action::Quit) => {}
        Action::Quit if super::git::action_running(state) => {
            // The user chooses between waiting for the Git action, stopping it, or staying (FR-085).
            open_dialog(state, DialogKind::QuitDuringGit);
            result.changed = true;
        }
        Action::Quit => {
            // The exit waits for the run to end, and the run ends at once after a cancel (SC-014).
            super::runs::cancel_for_exit(state);
            result.effects.push(Effect::Quit);
        }
        Action::Send => super::runs::send(state, &mut result),
        Action::Run => super::runs::run(state, &mut result),
        Action::CancelRun => {
            // Ctrl+C stops the operation of the panel with the focus first: a search of the response,
            // or a Git action. Then it stops the run, and then a Git action of a closed panel.
            let stopped = (state.focus == Focus::Response
                && super::response_view::cancel_search(state, &mut result))
                || (state.focus == Focus::Git && super::git::cancel(state, &mut result));
            if stopped {
                return result;
            }
            if token::cancel(state, &mut result) {
            } else if state.run.is_some() {
                super::runs::cancel(state, &mut result);
            } else {
                super::git::cancel(state, &mut result);
            }
        }
        Action::ResponseTab(delta) => super::response_view::tab(state, &mut result, delta),
        Action::ResponseSide(delta) => super::response_view::side(state, &mut result, delta),
        Action::ResponseMove(delta) => super::response_view::move_by(state, &mut result, delta),
        Action::ResponsePage(delta) => {
            let rows = delta.saturating_mul(ViewRows::page(state.view.response));
            super::response_view::move_by(state, &mut result, rows);
        }
        Action::ResponseHome => super::response_view::home(state, &mut result),
        Action::ResponseEnd => super::response_view::end(state, &mut result),
        Action::ResponseList => super::response_view::toggle_list(state, &mut result),
        Action::ResponseOpen => super::response_view::open_list_entry(state, &mut result),
        Action::ResponseMode => super::response_view::toggle_mode(state, &mut result),
        Action::ResponseSearch => super::response_view::search_open(state, &mut result),
        Action::ResponseMatch(delta) => {
            super::response_view::search_match(state, &mut result, delta)
        }
        Action::FocusPanel(panel) => {
            if !leave_text(state, &mut result) {
                return result;
            }
            state.focus = panel;
            result.changed = true;
        }
        Action::TreeClick(index) => {
            if !leave_text(state, &mut result) {
                return result;
            }
            if let Some(workspace) = state.workspace.as_mut()
                && let Some(row) = workspace.tree.rows.get(index)
            {
                workspace.tree.selected = Some(row.path.clone());
            }
            state.focus = Focus::Tree;
            let activated = update(state, Action::TreeActivate);
            result.effects.extend(activated.effects);
            result.changed = true;
        }
        Action::ResponseTabAt(position) => {
            if !leave_text(state, &mut result) {
                return result;
            }
            super::response_view::tab_at(state, &mut result, position);
        }
        Action::ResponseRow(index) => {
            state.focus = Focus::Response;
            super::response_view::select_row(state, &mut result, index);
        }
        Action::EditorClick { field, entry, part } => {
            if !leave_text(state, &mut result) {
                return result;
            }
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) {
                open.field = field;
                open.list_entry = entry;
                open.part = part;
                state.focus = Focus::Editor;
                result.changed = true;
                let activated = update(state, Action::EditorActivate);
                result.effects.extend(activated.effects);
            }
        }
        Action::DialogChoose(position) => {
            // A click chooses the button or the row, and does what Enter does.
            let chosen = match state.overlay {
                Some(Overlay::Confirmation) => state.dialog.as_mut().map(|dialog| {
                    dialog.selected = position.min(dialog.kind.choices().len() - 1);
                    Action::DialogConfirm
                }),
                Some(Overlay::EnvironmentSelector) => {
                    state.environment_cursor =
                        position.min(state.environment_choices.len().saturating_sub(1));
                    Some(Action::DialogConfirm)
                }
                Some(Overlay::ChoiceList) => state.choices.as_mut().map(|list| {
                    list.cursor = position.min(list.options.len() - 1);
                    Action::DialogConfirm
                }),
                Some(Overlay::Preferences) => {
                    state.form_row = position.min(FORM_ROWS - 1);
                    Some(Action::FormChange)
                }
                _ => None,
            };
            if let Some(action) = chosen {
                let confirmed = update(state, action);
                result.effects.extend(confirmed.effects);
                result.changed = true;
            }
        }
        Action::Copy => super::copy::copy_selected(state, &mut result),
        Action::CopyRows => super::copy::copy_rows(state, &mut result),
        Action::ExternalEdit => {
            if state.overlay.is_none()
                && !git_editing(state)
                && edits::commit_running_edit(state, &mut result)
            {
                external_edit(state, &mut result);
            }
        }
        Action::ExternalEdited { path, outcome } => {
            apply_external(state, &path, outcome);
            result.changed = true;
        }
        Action::HelpMove(delta) => {
            let view = state.view;
            if state.overlay == Some(Overlay::LogViewer) {
                // The newest entry is the last row, so the scroll counts from the end.
                let last = ViewRows::last_top(state.logger.entries().len(), view.log);
                state.log_scroll = state
                    .log_scroll
                    .saturating_add_signed(delta.saturating_neg())
                    .min(last);
            } else {
                let last = ViewRows::last_top(view.help_total, view.help);
                state.help_scroll = state.help_scroll.saturating_add_signed(delta).min(last);
            }
            result.changed = true;
        }
        Action::HelpPage(delta) => {
            let height = match state.overlay {
                Some(Overlay::LogViewer) => state.view.log,
                _ => state.view.help,
            };
            let rows = delta.saturating_mul(ViewRows::page(height));
            return update(state, Action::HelpMove(rows));
        }
        Action::CloseOverlay if git_editing(state) => {
            super::git::end_edit(state, &mut result);
        }
        Action::Text(edit) if git_editing(state) => {
            if let Some(panel) = state.git.as_mut() {
                apply_edit(&mut panel.message, edit);
            }
            result.changed = true;
        }
        Action::TextConfirm if git_editing(state) => {
            if let Some(panel) = state.git.as_mut() {
                panel.message.insert('\n');
            }
            result.changed = true;
        }
        Action::GitToggle => {
            if leave_text(state, &mut result) {
                super::git::toggle(state, &mut result);
            }
        }
        Action::GitRefresh => super::git::refresh(state, &mut result),
        Action::GitMove(delta) => super::git::move_by(state, &mut result, delta),
        Action::GitSelect(index) => {
            super::git::end_edit(state, &mut result);
            state.focus = Focus::Git;
            super::git::select(state, &mut result, index);
        }
        Action::GitPage(delta) => {
            let rows = delta.saturating_mul(ViewRows::page(state.view.diff));
            super::git::scroll_diff(state, &mut result, rows);
        }
        Action::GitSide(delta) => super::git::side(state, &mut result, delta),
        Action::GitScroll(delta) => super::git::scroll_diff(state, &mut result, delta),
        Action::GitStage => super::git::toggle_stage(state, &mut result),
        Action::GitEdit => super::git::edit_message(state, &mut result),
        Action::GitCommit => super::git::commit(state, &mut result),
        Action::GitPull => super::git::pull(state, &mut result),
        Action::GitPush => super::git::push(state, &mut result),
        Action::CloseOverlay if response_search_open(state) => {
            super::response_view::search_close_input(state, &mut result)
        }
        Action::Text(edit) if response_search_open(state) => {
            if let Some(input) = state
                .response
                .as_mut()
                .and_then(|view| view.search_input.as_mut())
            {
                apply_edit(input, edit);
            }
            result.changed = true;
        }
        Action::TextConfirm if response_search_open(state) => {
            super::response_view::search_confirm(state, &mut result)
        }
        Action::NextPanel | Action::PreviousPanel if state.overlay.is_some() => {}
        Action::NextPanel | Action::PreviousPanel => {
            if leave_text(state, &mut result) {
                let delta = if matches!(action, Action::NextPanel) {
                    1
                } else {
                    -1
                };
                state.move_focus(delta);
                result.changed = true;
            }
        }
        Action::Resize => result.changed = true,
        // The open sign-in dialog has done its own actions before this match.
        Action::Tick
        | Action::SignInCopy
        | Action::SignInConfirm
        | Action::SignInCancel
        | Action::SignInScroll(_) => {}
        Action::CloseOverlay if state.overlay == Some(Overlay::ChoiceList) => {
            choices::close(state, &mut result);
        }
        Action::CloseOverlay => {
            // Escape closes the window first. Without one, it closes the find box, or it ends the
            // edit and keeps the text.
            if state.overlay.is_some() {
                result.changed = true;
                state.pending_delete = None;
                state.comment_loss = None;
                state.waiting = None;
                state.dialog = None;
                state.overlay = None;
                state.path_input = None;
                state.name_draft = None;
                state.preferences_draft = None;
                return result;
            }
            let find = state
                .workspace
                .as_mut()
                .and_then(|workspace| workspace.tree.find.take());
            if find.is_some() {
                result.changed = true;
            } else {
                edits::commit_running_edit(state, &mut result);
            }
        }
        Action::TreePage(delta) => {
            let rows = delta.saturating_mul(ViewRows::page(state.view.tree));
            return update(state, Action::TreeMove(rows));
        }
        Action::TreeMove(delta) => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.move_by(delta);
                result.changed = true;
            }
        }
        Action::TreeHome => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.home();
                result.changed = true;
            }
        }
        Action::TreeEnd => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.end();
                result.changed = true;
            }
        }
        Action::TreeActivate => {
            let selected = state
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.tree.selected_row().cloned());
            if let Some(row) = selected {
                match row.kind {
                    ItemKind::Folder => {
                        if let Some(workspace) = state.workspace.as_mut() {
                            workspace.set_folder_open(&row.path, !row.open);
                        }
                        result.changed = true;
                    }
                    ItemKind::Request => {
                        activate(state, &mut result, Action::OpenRequest(row.path));
                    }
                }
            }
        }
        Action::TreeSetOpen(open) => {
            let selected = state
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.tree.selected_row().cloned());
            if let Some(row) = selected.filter(|row| row.kind == ItemKind::Folder)
                && let Some(workspace) = state.workspace.as_mut()
            {
                workspace.set_folder_open(&row.path, open);
                result.changed = true;
            }
        }
        Action::TreeResize(delta) => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.resize(delta);
                result.changed = true;
            }
        }
        Action::ToggleTree => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.visible = !workspace.tree.visible;
                result.changed = true;
            }
            if state.workspace.as_ref().is_some_and(|w| !w.tree.visible)
                && state.focus == Focus::Tree
            {
                state.move_focus(1);
            }
        }
        Action::FindOpen => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.find = Some(TextInput::new(true, false));
                workspace.tree.found.clear();
                state.focus = Focus::Tree;
                result.changed = true;
            }
        }
        Action::NewRequest => manage::new_request(state, &mut result),
        Action::NewFolder => manage::new_folder(state, &mut result),
        Action::NewCollection => manage::new_collection(state, &mut result),
        Action::RenameItem => manage::rename(state, &mut result),
        Action::DeleteItem => manage::delete(state, &mut result),
        Action::OpenEnvironment => {
            result.changed = true;
            if let Some(refusal) = state.refusal(Work::Environment) {
                state.set_status(Level::Warning, refusal);
            } else if state.workspace.is_some() {
                state.environment_choices = vec![None];
                state.environment_cursor = 0;
                state.overlay = Some(Overlay::EnvironmentSelector);
                let inner = update(state, Action::Files(Operation::ListEnvironments));
                result.effects.extend(inner.effects);
            }
        }
        Action::Reveal if state.focus == Focus::Response && state.response.is_some() => {
            super::response_view::toggle_reveal(state, &mut result);
        }
        Action::Reveal => {
            result.changed = true;
            if let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref()) {
                let path = open.path.clone();
                state.revealed = if state.revealed.as_ref() == Some(&path) {
                    None
                } else {
                    Some(path)
                };
                let revealed = state.revealed.is_some();
                // A text field in progress follows the reveal. A name is no secret.
                let _ = edit_field(state, |open, _, secret| {
                    if let Some(input) = open.input.as_mut() {
                        input.set_masked(secret && !revealed);
                    }
                    Ok(())
                });
            }
        }
        Action::Reload => {
            let inner = update(state, Action::Files(Operation::Scan));
            result.effects.extend(inner.effects);
            result.changed = true;
        }
        Action::OpenCollection => {
            collection::open_prompt(state, &mut result);
        }
        Action::Text(edit) if state.overlay == Some(Overlay::NameInput) => {
            if let Some(draft) = state.name_draft.as_mut() {
                apply_edit(&mut draft.input, edit);
                result.changed = true;
            }
        }
        Action::DialogMove(delta) if state.overlay == Some(Overlay::ChoiceList) => {
            choices::move_by(state, &mut result, delta);
        }
        Action::DialogConfirm if state.overlay == Some(Overlay::ChoiceList) => {
            choices::confirm(state, &mut result);
        }
        Action::DialogMove(delta) if state.overlay == Some(Overlay::EnvironmentSelector) => {
            let last = state.environment_choices.len().saturating_sub(1) as isize;
            let next = (state.environment_cursor as isize)
                .saturating_add(delta)
                .clamp(0, last);
            state.environment_cursor = next as usize;
            result.changed = true;
        }
        Action::DialogConfirm if state.overlay == Some(Overlay::EnvironmentSelector) => {
            let choice = state
                .environment_choices
                .get(state.environment_cursor)
                .cloned()
                .flatten();
            state.overlay = None;
            result.changed = true;
            let Some(workspace) = state.workspace.as_mut() else {
                return result;
            };
            // The choice also replaces the environment file of the start (FR-015).
            let same = workspace.environment == choice && state.options.environment_file.is_none();
            if !same {
                workspace.environment = choice;
                state.options.environment_file = None;
                // The captured values and the cookies belong to the old environment (FR-072).
                state.clear_session();
            }
        }
        Action::DialogMove(delta) if state.overlay == Some(Overlay::NameInput) => {
            manage::cycle_protocol(state, delta, &mut result);
        }
        Action::TextConfirm if state.overlay == Some(Overlay::NameInput) => {
            manage::submit(state, &mut result);
        }
        Action::Text(edit) if state.overlay == Some(Overlay::PathInput) => {
            if let Some(input) = state.path_input.as_mut() {
                apply_edit(input, edit);
                result.changed = true;
            }
        }
        Action::TextConfirm if state.overlay == Some(Overlay::PathInput) => {
            collection::change_collection(state, &mut result);
        }
        Action::Text(edit) => {
            if let Some(workspace) = state.workspace.as_mut() {
                if let Some(find) = workspace.tree.find.as_mut() {
                    apply_edit(find, edit);
                    let query = find.text();
                    workspace
                        .tree
                        .select_matching(workspace.collection.items(), &query);
                    result.changed = true;
                } else if let Some(input) = workspace.open.as_mut().and_then(|o| o.input.as_mut()) {
                    apply_edit(input, edit);
                    result.changed = true;
                }
            }
        }
        Action::TextConfirm => {
            let finding = state
                .workspace
                .as_mut()
                .and_then(|workspace| workspace.tree.find.take())
                .is_some();
            if finding {
                result.changed = true;
            } else {
                let outcome = edit_field(state, |open, field, secret| {
                    if field.kind == FieldKind::MultilineText {
                        // Enter adds a line in a multiline field, and Escape ends the edit.
                        if let Some(input) = open.input.as_mut() {
                            input.insert('\n');
                        }
                        return Ok(());
                    }
                    let named = open.input.is_some()
                        && open.selected_entry(field).is_some()
                        && open.part == EntryPart::Name;
                    open.commit_input(field)?;
                    if named {
                        // After the name comes the value. An empty value is typed at once.
                        open.part = EntryPart::Value;
                        let empty = open
                            .selected_entry(field)
                            .and_then(|index| open.entry_parts(field, index))
                            .is_some_and(|parts| parts.value.is_empty());
                        if empty {
                            open.start_input(field, secret);
                        }
                    }
                    Ok(())
                });
                settle(state, &mut result, outcome);
            }
        }
        Action::OpenOverlay(overlay) => {
            if overlay == Overlay::Preferences {
                state.preferences_draft = Some(state.preferences.clone());
                state.form_row = 0;
            }
            state.help_scroll = 0;
            state.log_scroll = 0;
            // The new window takes the place of an open one, so an unfinished question ends.
            state.waiting = None;
            state.pending_delete = None;
            state.dialog = None;
            state.path_input = None;
            state.name_draft = None;
            state.overlay = Some(overlay);
            result.changed = true;
        }
        Action::OpenDialog(kind) => {
            state.dialog = Some(Dialog::new(kind));
            state.overlay = Some(Overlay::Confirmation);
            result.changed = true;
        }
        Action::DialogMove(delta) => {
            if let Some(dialog) = state.dialog.as_mut() {
                let before = dialog.selected;
                dialog.move_by(delta);
                result.changed = dialog.selected != before;
            }
        }
        Action::DialogConfirm => {
            if let Some(dialog) = state.dialog.take() {
                let choice = dialog.choice();
                state.dialog_result = Some(choice);
                state.overlay = None;
                result.changed = true;
                answer(state, &mut result, dialog.kind, choice);
            }
        }
        Action::TabMove(delta) => {
            if !leave_text(state, &mut result) {
                return result;
            }
            let registry = Arc::clone(&state.registry);
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut())
                && let Some(tabs) = open.document.tabs(&registry)
            {
                open.move_tab(delta, tabs.len());
                state.focus = Focus::Editor;
                result.changed = true;
            }
        }
        Action::EditorPage(delta) => {
            let rows = delta.saturating_mul(ViewRows::page(state.view.editor));
            return update(state, Action::EditorMove(rows));
        }
        // The wheel over a text in progress moves the cursor of that text.
        Action::EditorMove(delta) if editing_value(state) => {
            let input = state
                .workspace
                .as_mut()
                .and_then(|workspace| workspace.open.as_mut()?.input.as_mut());
            if let Some(input) = input.filter(|input| !input.single_line()) {
                input.move_lines(delta);
                result.changed = true;
            }
        }
        Action::EditorMove(delta) => {
            let registry = Arc::clone(&state.registry);
            let token_row = token::has_row(state);
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut())
                && let Some(tabs) = open.document.tabs(&registry)
            {
                let fields = open.visible_fields(tabs);
                open.move_rows(delta, &fields, token_row);
                result.changed = true;
            }
        }
        Action::EditorPart(delta) => {
            let outcome = edit_field(state, |open, field, _| {
                if open.selected_entry(field).is_some() {
                    open.move_part(delta, field);
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        // An edit in progress is written before the next change of the same field.
        Action::EditorActivate
        | Action::EditorChange
        | Action::EditorAdd
        | Action::EditorRemove
        | Action::EditorClear
            if !edits::commit_running_edit(state, &mut result) => {}
        Action::EditorActivate if choices::open(state, &mut result, true) => {}
        Action::EditorChange if choices::open(state, &mut result, false) => {}
        Action::EditorActivate => {
            let outcome = edit_field(state, |open, field, secret| match field.kind {
                FieldKind::Toggle => open.flip_toggle(field),
                _ => {
                    open.start_input(field, secret);
                    Ok(())
                }
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorChange => {
            let outcome = edit_field(state, |open, field, _| match field.kind {
                FieldKind::Toggle => open.flip_toggle(field),
                FieldKind::KeyValueList => match open.list_entry {
                    Some(index) => open.toggle_entry(field, index),
                    None => Ok(()),
                },
                _ => Ok(()),
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorAdd => {
            let outcome = edit_field(state, |open, field, _| {
                if field.kind == FieldKind::KeyValueList {
                    let index = open.add_entry(field)?;
                    // The user types the name at once, and Enter goes to the value.
                    open.list_entry = Some(index);
                    open.part = EntryPart::Name;
                    open.start_input(field, false);
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorRemove => {
            let outcome = edit_field(state, |open, field, _| {
                if let Some(index) = open.selected_entry(field) {
                    open.remove_entry(field, index)?;
                    let left = open.entry_count(field);
                    open.list_entry = (left > 0).then(|| index.min(left - 1));
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorClear => {
            let outcome = edit_field(state, |open, field, _| {
                // A list has no single value, and the other fields go back to their default.
                let choice = matches!(field.kind, FieldKind::Choice { .. });
                if !(choice && open.clear_choice(field)?) {
                    open.restore_default(field)?;
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::Save => {
            // An edit in progress is written first, so the save has the value that the user sees.
            if state.overlay.is_none() && edits::commit_running_edit(state, &mut result) {
                start_new_save(state, &mut result);
            }
        }
        Action::EditorDiscard => {
            if edits::commit_running_edit(state, &mut result) && edits::edited(state) {
                open_dialog(state, DialogKind::DiscardEdits);
                result.changed = true;
            }
        }
        Action::FormMove(delta) => {
            if state.overlay == Some(Overlay::Preferences) {
                let last = FORM_ROWS - 1;
                let next = state.form_row.saturating_add_signed(delta).min(last);
                result.changed = next != state.form_row;
                state.form_row = next;
            }
        }
        Action::FormChange if choices::open_preference(state, &mut result) => {}
        Action::FormChange => {
            if let Some(draft) = state.preferences_draft.as_mut() {
                draft.toggle(state.form_row);
                result.changed = true;
            }
        }
        Action::FormSave => {
            if let Some(draft) = state.preferences_draft.clone() {
                result.effects.push(Effect::SavePreferences(draft));
            }
        }
        Action::PreferencesSaved(None) => {
            let mut notice = "tui.notice.preferences_saved";
            if let Some(draft) = state.preferences_draft.take() {
                // The catalog is read at the start, so a new language needs a new start.
                if draft.language() != state.preferences.language() {
                    notice = "tui.notice.language_next_start";
                }
                // The flag of the start stays until the user changes the value (FR-055).
                if draft.ram_limit != state.preferences.ram_limit {
                    state.options.ram_limit = draft.ram_limit;
                }
                state.preferences = draft;
            }
            state.overlay = None;
            state.set_status(Level::Info, Message::new(notice, Vec::new()));
            result.changed = true;
        }
        Action::PreferencesSaved(Some(message)) => {
            // The form stays open, so the user can try again.
            state.set_status(Level::Error, message);
            result.changed = true;
        }
        Action::Token(button) => {
            token::act(state, &mut result, button);
            if button == TokenButton::Reveal {
                return update(state, Action::Reveal);
            }
        }
        Action::TokenClick(button) => {
            if !leave_text(state, &mut result) {
                return result;
            }
            state.focus = Focus::Editor;
            result.changed = true;
            let clicked = update(state, Action::Token(button));
            result.effects.extend(clicked.effects);
        }
        Action::FolderSettings => {
            let selected = state
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.tree.selected_row().cloned());
            match selected.filter(|row| row.kind == ItemKind::Folder) {
                Some(row) => activate(state, &mut result, Action::OpenSettings(row.path)),
                None => {
                    state.set_status(
                        Level::Warning,
                        Message::new("tui.notice.select_folder", Vec::new()),
                    );
                    result.changed = true;
                }
            }
        }
        Action::CollectionSettings => {
            activate(
                state,
                &mut result,
                Action::OpenSettings(std::path::PathBuf::new()),
            );
        }
        Action::OpenRequest(_) | Action::OpenSettings(_) => {
            let (path, settings) = match action {
                Action::OpenSettings(path) => (path, true),
                Action::OpenRequest(path) => (path, false),
                _ => return result,
            };
            let root = state.workspace.as_ref().map(|workspace| {
                (
                    workspace.collection.root().to_path_buf(),
                    workspace.collection.access().clone(),
                )
            });
            if let Some((root, access)) = root {
                if state.busy {
                    state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
                } else {
                    let generation = state.begin_task(TaskKind::Open);
                    state.busy = true;
                    result.effects.push(Effect::Open(OpenJob {
                        root,
                        access,
                        generation,
                        path,
                        settings,
                    }));
                }
                result.changed = true;
            }
        }
        Action::Files(operation) => {
            // Without a collection, only a different or a new one can be opened, and it brings its own
            // root.
            let location = match (&state.workspace, &operation) {
                (Some(workspace), _) => Some((
                    workspace.collection.root().to_path_buf(),
                    workspace.collection.access().clone(),
                )),
                (
                    None,
                    Operation::ChangeCollection { path } | Operation::CreateCollection { path },
                ) => Some((path.clone(), Default::default())),
                (None, _) => None,
            };
            if let Some((root, access)) = location {
                let work = match operation {
                    Operation::Scan
                    | Operation::ChangeCollection { .. }
                    | Operation::CreateCollection { .. } => Work::Reload,
                    Operation::ListEnvironments => Work::Environment,
                    _ => Work::Change,
                };
                if let Some(refusal) = state.refusal(work) {
                    // One file job at a time, so two writes never overlap (FR-101).
                    state.set_status(Level::Warning, refusal);
                } else {
                    let generation = state.begin_task(operation.kind());
                    state.busy = true;
                    result.effects.push(Effect::Files(FileJob {
                        root,
                        access,
                        generation,
                        operation,
                    }));
                }
                result.changed = true;
            }
        }
        Action::Task {
            kind,
            generation,
            event,
        } => {
            // A message of an older task of the same kind is ignored (R3).
            if state.accepts(kind, generation) {
                match event {
                    TaskEvent::Completed(Some(message)) => {
                        state.set_status(Level::Info, message);
                        result.changed = true;
                    }
                    TaskEvent::Completed(None) => {}
                    TaskEvent::Opened {
                        path,
                        document,
                        prefix,
                    } => {
                        opened(state, path, document, prefix);
                        result.changed = true;
                    }
                    TaskEvent::Authorization { path, view } => token::on_view(state, &path, view),
                    TaskEvent::SignIn(event) => {
                        sign_in::on_event(state, event);
                        result.changed = true;
                    }
                    TaskEvent::TokenFinished(done) => {
                        token::on_finished(state, *done);
                        result.changed = true;
                    }
                    TaskEvent::CommentLoss { operation, file } => {
                        state.busy = false;
                        ask_comment_loss(state, Some(&file));
                        state.comment_loss = Some(CommentLoss::Operation(operation));
                        result.changed = true;
                    }
                    TaskEvent::Saved {
                        path,
                        document,
                        prefix,
                        collection,
                    } => {
                        state.busy = false;
                        state.redactor_stale = true;
                        state.token.stale = true;
                        let saved = match document {
                            OpenDocument::Request(_) => "tui.notice.saved",
                            OpenDocument::Settings(_) => "tui.notice.settings_saved",
                        };
                        if let Some(workspace) = state.workspace.as_mut() {
                            if let Some(collection) = collection {
                                workspace.replace(collection);
                            }
                            if let Some(open) = workspace.open.as_mut().filter(|o| o.path == path) {
                                open.document = document;
                                open.saved_prefix = prefix.or(open.saved_prefix.take());
                            }
                        }
                        state.set_status(Level::Info, Message::new(saved, Vec::new()));
                        result.changed = true;
                        edits::resume(state, &mut result);
                    }
                    TaskEvent::SaveFailed(failure) => {
                        state.busy = false;
                        match failure {
                            SaveFailure::Conflict => open_dialog(state, DialogKind::FileChanged),
                            SaveFailure::CommentLoss => ask_comment_loss(state, None),
                            SaveFailure::CollectionCommentLoss(file) => {
                                ask_comment_loss(state, Some(&file));
                                state.comment_loss = Some(CommentLoss::CollectionFile);
                            }
                            SaveFailure::Other(message) => {
                                state.waiting = None;
                                state.set_status(Level::Error, message);
                            }
                        }
                        result.changed = true;
                    }
                    TaskEvent::Redactor(redactor) => {
                        state.redactor = *redactor;
                        super::git::mask_diff(state);
                        result.changed = true;
                    }
                    TaskEvent::CopyReady(slot) => {
                        super::copy::finish(state, &mut result, slot);
                    }
                    TaskEvent::RunEvent(event) => {
                        super::runs::on_event(state, event);
                        result.changed = true;
                    }
                    TaskEvent::RunFinished(done) => {
                        super::runs::on_finished(state, done);
                        result.changed = true;
                        let steps = state.results.as_ref().map_or(0, |r| r.entries().len());
                        super::response_view::open(state, 0, &mut result);
                        if steps > 1 {
                            super::response_view::toggle_list(state, &mut result);
                        }
                    }
                    TaskEvent::Loaded(loaded) => {
                        super::response_view::apply_loaded(state, &mut result, *loaded);
                    }
                    TaskEvent::GitFinished(outcome) => {
                        super::git::on_finished(state, &mut result, *outcome);
                    }
                    TaskEvent::SearchProgress(done) => {
                        super::response_view::search_progress(state, &mut result, done);
                    }
                    TaskEvent::SearchFinished(found) => {
                        super::response_view::search_finished(state, &mut result, found);
                    }
                    TaskEvent::Environments { names } => {
                        state.busy = false;
                        let current = state.workspace.as_ref().and_then(|w| w.environment.clone());
                        state.environment_choices = std::iter::once(None)
                            .chain(names.into_iter().map(Some))
                            .collect();
                        state.environment_cursor = state
                            .environment_choices
                            .iter()
                            .position(|choice| *choice == current)
                            .unwrap_or(0);
                        result.changed = true;
                    }
                    TaskEvent::Renamed {
                        collection,
                        from,
                        to,
                        document,
                    } => {
                        state.busy = false;
                        if let Some(workspace) = state.workspace.as_mut() {
                            workspace.replace(collection);
                            workspace.tree.selected = Some(to.clone());
                        }
                        manage::on_renamed(state, &from, to, document, &mut result);
                        result.changed = true;
                    }
                    TaskEvent::Scanned { collection, .. } => {
                        state.busy = false;
                        state.redactor_stale = true;
                        state.token.stale = true;
                        let previous = collection::root_of(state);
                        match state.workspace.as_mut() {
                            Some(workspace) => workspace.replace(collection),
                            None => state.workspace = Some(Workspace::new(collection, None)),
                        }
                        manage::on_scanned(state, &mut result);
                        collection::after_scan(state, &mut result, previous);
                        result.changed = true;
                    }
                    TaskEvent::Failed { operation, message } => match operation {
                        // A failed window leaves the panel as it was, and only the view stops loading.
                        "view" => {
                            if let Some(view) = state.response.as_mut() {
                                view.loading = false;
                            }
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                        "search" => {
                            if let Some(search) =
                                state.response.as_mut().and_then(|v| v.search.as_mut())
                            {
                                search.running = false;
                            }
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                        "run" => {
                            state.run = None;
                            // The session of the run is lost, and its tokens with it.
                            state.session.clear();
                            state.redactor_stale = true;
                            state.token.stale = true;
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                        "token" => {
                            state.token.active = None;
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                        "redactor" | "copy" => {
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                        _ => {
                            state.busy = false;
                            manage::on_failed(state);
                            if state.overlay == Some(Overlay::EnvironmentSelector) {
                                state.overlay = None;
                            }
                            state.set_status(Level::Error, message);
                            result.changed = true;
                        }
                    },
                }
            }
        }
    }
    result
}

/// Applies one edit to a text field.
pub(super) fn apply_edit(field: &mut TextInput, edit: TextEdit) {
    match edit {
        TextEdit::Insert(character) => field.insert(character),
        TextEdit::Paste(text) => field.paste(&text),
        TextEdit::Backspace => field.backspace(),
        TextEdit::Delete => field.delete(),
        TextEdit::Left => field.left(),
        TextEdit::Right => field.right(),
        TextEdit::Up => field.up(),
        TextEdit::Down => field.down(),
        TextEdit::Home => field.home(),
        TextEdit::End => field.end(),
    }
}

/// Runs one edit on the field under the cursor of the open request. The field comes from the
/// descriptor of the protocol. The last argument tells whether the value under the cursor must be
/// masked. Without an open request, or without a descriptor, nothing runs.
pub(super) fn edit_field(
    state: &mut AppState,
    change: impl FnOnce(&mut OpenRequest, &FieldDescriptor, bool) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    let registry = Arc::clone(&state.registry);
    let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) else {
        return Ok(());
    };
    let Some(tabs) = open.document.tabs(&registry) else {
        return Ok(());
    };
    let Some(field) = open.current_field(tabs).cloned() else {
        return Ok(());
    };
    let entry = open
        .selected_entry(&field)
        .and_then(|index| open.entry_parts(&field, index));
    let name = entry.as_ref().map_or("", |parts| parts.name.as_str());
    // The name of an entry is no secret, only its value.
    let editing_name = open.input.is_some() && entry.is_some() && open.part != EntryPart::Value;
    let secret = is_secret_entry(&field, name, &state.redactor)
        && !editing_name
        && state.revealed.as_ref() != Some(&open.path);
    // An edit can change the effective authorization.
    state.token.stale = true;
    change(open, &field, secret)
}

/// Ends the text field that is in use, because the user goes to another place. The text of an
/// edit stays in the request. It returns `false` after an error, and the field then stays open.
fn leave_text(state: &mut AppState, result: &mut Update) -> bool {
    if let Some(workspace) = state.workspace.as_mut() {
        workspace.tree.find = None;
    }
    super::git::end_edit(state, result);
    super::response_view::search_close_input(state, result);
    edits::commit_running_edit(state, result)
}

/// Opens the item of an open action. The open one only gets the focus, and its file is read again
/// when it has no edits. Another one waits for the prompt when edits would be lost (FR-014).
fn activate(state: &mut AppState, result: &mut Update, action: Action) {
    let (Action::OpenRequest(path) | Action::OpenSettings(path)) = &action else {
        return;
    };
    let same = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .is_some_and(|open| open.path == *path);
    if same {
        super::git::close(state);
        state.focus = Focus::Editor;
        result.changed = true;
        if edits::edited(state) {
            return;
        }
    } else if edits::must_wait(state, result, action.clone()) {
        return;
    }
    let inner = update(state, action);
    result.effects.extend(inner.effects);
    result.changed |= inner.changed;
}

/// The action that reads the open item again.
pub(super) fn open_again(open: &OpenRequest) -> Action {
    let path = open.path.clone();
    match open.document {
        OpenDocument::Request(_) => Action::OpenRequest(path),
        OpenDocument::Settings(_) => Action::OpenSettings(path),
    }
}

/// Shows an item that was read. A new read of the open item keeps the cursor and the focus, and it
/// never replaces edits that the user made in the meantime (FR-066).
fn opened(
    state: &mut AppState,
    path: std::path::PathBuf,
    document: OpenDocument,
    prefix: Option<String>,
) {
    state.busy = false;
    state.redactor_stale = true;
    state.token.stale = true;
    let known = document.has_tabs(&state.registry);
    let Some(workspace) = state.workspace.as_mut() else {
        return;
    };
    if let Some(open) = workspace.open.as_mut().filter(|open| open.path == path) {
        open.saved_prefix = prefix;
        if std::mem::take(&mut open.moved) {
            // The edits stay after a rename of the folder.
            if let (OpenDocument::Settings(edited), OpenDocument::Settings(fresh)) =
                (&mut open.document, document)
            {
                edited.rebase(*fresh);
            }
        } else if !open.modified() && open.input.is_none() {
            open.document = document;
            open.list_entry = None;
        }
        return;
    }
    let mut open = OpenRequest::new(path, document);
    open.saved_prefix = prefix;
    workspace.open = Some(open);
    if !known {
        // Without a descriptor the editor has no fields to show (FR-011).
        state.set_status(
            Level::Info,
            Message::new("tui.notice.no_descriptor", Vec::new()),
        );
    }
    super::git::close(state);
    state.focus = Focus::Editor;
}

/// Does what the user chose in a dialog. A cancel changes nothing, and it also forgets the action
/// that waited.
fn answer(state: &mut AppState, result: &mut Update, kind: DialogKind, choice: Choice) {
    match (kind, choice) {
        (DialogKind::UnsavedEdits, Choice::Save) => {
            // The waiting action continues when the save succeeds.
            if !start_new_save(state, result) {
                state.waiting = None;
            }
        }
        (DialogKind::UnsavedEdits, Choice::Discard) => {
            if edits::discard(state) {
                edits::resume(state, result);
            } else {
                state.waiting = None;
            }
        }
        (DialogKind::QuitDuringGit, Choice::Wait) => state.quit_after_git = true,
        (DialogKind::QuitDuringGit, Choice::StopAction) => {
            state.quit_after_git = true;
            super::git::cancel(state, result);
        }
        (DialogKind::DiscardEdits, Choice::Discard) | (DialogKind::FileChanged, Choice::Reload) => {
            // The file on the disk is the truth after both choices (FR-013, FR-064).
            state.waiting = None;
            let again = state
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.open.as_ref())
                .map(open_again);
            if let Some(again) = again
                && edits::discard(state)
            {
                let inner = update(state, again);
                result.effects.extend(inner.effects);
            }
        }
        (DialogKind::FileChanged, Choice::Overwrite) => {
            state.save_options.allow_overwrite = true;
            start_save(state, result);
        }
        (DialogKind::SaveDeletesComments, Choice::Continue) => {
            match state.comment_loss.take() {
                None => state.save_options.allow_comment_loss = true,
                Some(CommentLoss::CollectionFile) => {
                    state.collection_save_options.allow_comment_loss = true;
                }
                Some(CommentLoss::Operation(operation)) => {
                    // The name prompt of a rename comes back until the job ends.
                    state.overlay = state.name_draft.is_some().then_some(Overlay::NameInput);
                    let inner = update(state, Action::Files(operation));
                    result.effects.extend(inner.effects);
                    return;
                }
            }
            start_save(state, result);
        }
        (DialogKind::Delete, Choice::Delete) => manage::start_delete(state, result),
        _ => {
            if let Some(CommentLoss::Operation(_)) = state.comment_loss.take() {
                state.name_draft = None;
            }
            state.pending_delete = None;
            state.waiting = None;
        }
    }
}

/// Asks before a write deletes comments. The dialog names the file. `None` is the file of the open
/// item.
fn ask_comment_loss(state: &mut AppState, file: Option<&std::path::Path>) {
    state.comment_loss = None;
    let detail = state.workspace.as_ref().and_then(|workspace| {
        let file = file.or_else(|| Some(workspace.open.as_ref()?.document.path()))?;
        let file = file
            .strip_prefix(workspace.collection.root())
            .unwrap_or(file);
        Some(Message::new(
            "tui.dialog.save_deletes_comments.file",
            vec![("file", file.display().to_string())],
        ))
    });
    let detail = detail.into_iter().collect();
    state.dialog = Some(Dialog::with_detail(DialogKind::SaveDeletesComments, detail));
    state.overlay = Some(Overlay::Confirmation);
}

/// Opens a confirmation dialog of the given kind.
fn open_dialog(state: &mut AppState, kind: DialogKind) {
    state.dialog = Some(Dialog::new(kind));
    state.overlay = Some(Overlay::Confirmation);
}

/// Starts a save without the permissions of an earlier one.
fn start_new_save(state: &mut AppState, result: &mut Update) -> bool {
    state.save_options = WriteOptions::default();
    state.collection_save_options = WriteOptions::default();
    start_save(state, result)
}

/// Starts a save of the open item, unless a check stops it (FR-111). The check runs first, so
/// a literal secret keeps the edits and shows the field name. It returns `true` when the save
/// starts.
fn start_save(state: &mut AppState, result: &mut Update) -> bool {
    result.changed = true;
    if state.busy {
        state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
        return false;
    }
    let registry = Arc::clone(&state.registry);
    let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref()) else {
        return false;
    };
    if !open.modified() {
        state.set_status(
            Level::Info,
            Message::new("tui.notice.unchanged", Vec::new()),
        );
        return false;
    }
    let tabs = open.document.tabs(&registry).unwrap_or_default();
    if let Some(name) = literal_secret(open, tabs, &state.redactor) {
        state.set_status(
            Level::Error,
            Message::new("tui.error.secret_literal", vec![("field", name)]),
        );
        return false;
    }
    let generation = state.begin_task(TaskKind::FileChange);
    state.busy = true;
    result.effects.push(Effect::Save(SaveRequest {
        generation,
        options: state.save_options,
        collection_options: state.collection_save_options,
    }));
    true
}

/// Shows the failure of an edit in the status bar. A failure leaves the state as it was.
pub(super) fn settle(state: &mut AppState, result: &mut Update, outcome: Result<(), CoreError>) {
    result.changed = true;
    if let Err(error) = outcome {
        state.set_status(Level::Error, Message::new(error.key(), error.args()));
    }
}

/// Starts the external editor on the selected multiline text, or the first one that is visible.
fn external_edit(state: &mut AppState, result: &mut Update) {
    let registry = Arc::clone(&state.registry);
    let target = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .and_then(|open| {
            let tabs = open.document.tabs(&registry)?;
            let fields = open.visible_fields(tabs);
            let selected = fields
                .get(open.field)
                .copied()
                .filter(|field| field.kind == FieldKind::MultilineText);
            // Without a selected one, the first one of the request opens, also from another tab.
            let field = selected.or_else(|| {
                tabs.iter()
                    .flat_map(|tab| visible_fields(tab, &open.document))
                    .find(|field| field.kind == FieldKind::MultilineText)
            })?;
            Some(ExternalEdit {
                path: field.payload_path.to_owned(),
                text: open.text_of(field),
                suffix: external_editor::suffix(field.editor.content_type),
            })
        });
    match target {
        Some(edit) => result.effects.push(Effect::External(edit)),
        None => state.set_status(
            Level::Error,
            Message::new("tui.error.editor_no_body", Vec::new()),
        ),
    }
    result.changed = true;
}

/// Puts the text of the editor in the field, when it changed. An error leaves the old text.
fn apply_external(
    state: &mut AppState,
    path: &str,
    outcome: Result<String, external_editor::EditorError>,
) {
    match outcome {
        Ok(text) => {
            let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) else {
                return;
            };
            let current = open.document.field(path).and_then(|node| node.as_str());
            if text == current.unwrap_or("") {
                return;
            }
            // The number of lines can be different now.
            open.list_entry = None;
            state.token.stale = true;
            match open.write_text(path, &text) {
                Ok(()) => state.set_status(
                    Level::Info,
                    Message::new("tui.notice.edit_applied", Vec::new()),
                ),
                Err(error) => state.set_status(Level::Error, Message::new(error.key(), Vec::new())),
            }
        }
        Err(error) => state.set_status(Level::Error, Message::new(error.key(), Vec::new())),
    }
}

/// True while a value of the open request is a text field.
fn editing_value(state: &AppState) -> bool {
    state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .is_some_and(|open| open.input.is_some())
}

/// True while the commit message takes the typed text.
fn git_editing(state: &AppState) -> bool {
    state.git.as_ref().is_some_and(|panel| panel.editing)
}

/// True while the search box of the response panel is open, so its keys edit the search text.
fn response_search_open(state: &AppState) -> bool {
    state
        .response
        .as_ref()
        .is_some_and(|view| view.search_input.is_some())
}

#[cfg(test)]
mod tests {
    use apiman_engine::report::Message;

    use super::*;
    use crate::app::{AppState, DialogKind, Focus, Overlay, TaskKind, Workspace};
    use crate::preferences::Preferences;
    use crate::tasks::Operation;

    fn state() -> AppState {
        AppState::new(Preferences::default())
    }

    #[test]
    fn panels_cycle_in_both_directions() {
        let mut state = state();
        // The Git panel is closed, so the focus never goes there.
        let order = [Focus::Editor, Focus::Response, Focus::Tree];
        for expected in order {
            assert!(update(&mut state, Action::NextPanel).changed);
            assert_eq!(state.focus, expected);
        }
        update(&mut state, Action::PreviousPanel);
        assert_eq!(state.focus, Focus::Response);
    }

    #[test]
    fn quit_gives_one_effect_and_no_frame() {
        let mut state = state();
        let result = update(&mut state, Action::Quit);
        assert_eq!(result.effects, [Effect::Quit]);
        assert!(!result.changed);
    }

    #[test]
    fn resize_needs_a_frame() {
        let mut state = state();
        assert!(update(&mut state, Action::Resize).changed);
        assert!(update(&mut state, Action::Resize).effects.is_empty());
    }

    #[test]
    fn closing_an_overlay_changes_the_screen_only_when_one_is_open() {
        let mut state = state();
        assert!(!update(&mut state, Action::CloseOverlay).changed);
        state.overlay = Some(Overlay::Help);
        assert!(update(&mut state, Action::CloseOverlay).changed);
        assert_eq!(state.overlay, None);
    }

    #[test]
    fn a_dialog_cancel_changes_nothing_else() {
        let mut state = state();
        update(&mut state, Action::OpenDialog(DialogKind::UnsavedEdits));
        assert_eq!(state.overlay, Some(Overlay::Confirmation));
        update(&mut state, Action::CloseOverlay);
        assert!(state.dialog.is_none());
        assert_eq!(state.dialog_result, None);
    }

    #[test]
    fn a_confirmed_dialog_records_its_choice() {
        let mut state = state();
        update(&mut state, Action::OpenDialog(DialogKind::UnsavedEdits));
        update(&mut state, Action::DialogMove(1));
        update(&mut state, Action::DialogConfirm);
        assert_eq!(state.dialog_result, Some(crate::app::Choice::Discard));
        assert_eq!(state.overlay, None);
    }

    #[test]
    fn the_form_saves_its_draft_as_an_effect() {
        let mut state = state();
        update(&mut state, Action::OpenOverlay(Overlay::Preferences));
        update(&mut state, Action::FormMove(3));
        update(&mut state, Action::FormChange);
        let result = update(&mut state, Action::FormSave);
        let [Effect::SavePreferences(saved)] = result.effects.as_slice() else {
            panic!("one save effect");
        };
        assert!(!saved.mouse);
        // The saved values are not applied until the save succeeds.
        assert!(state.preferences.mouse);
    }

    #[test]
    fn a_failed_save_keeps_the_form_open_with_the_message() {
        let mut state = state();
        update(&mut state, Action::OpenOverlay(Overlay::Preferences));
        update(
            &mut state,
            Action::PreferencesSaved(Some(Message::new("tui.error.preferences_save", Vec::new()))),
        );
        assert_eq!(state.overlay, Some(Overlay::Preferences));
        assert!(state.preferences_draft.is_some());
        assert_eq!(state.status.as_ref().unwrap().level, Level::Error);
    }

    #[test]
    fn a_successful_save_applies_the_draft_and_closes_the_form() {
        let mut state = state();
        update(&mut state, Action::OpenOverlay(Overlay::Preferences));
        update(&mut state, Action::FormMove(1));
        update(&mut state, Action::FormChange);
        update(&mut state, Action::DialogMove(1));
        update(&mut state, Action::DialogConfirm);
        update(&mut state, Action::PreferencesSaved(None));
        assert_eq!(state.overlay, None);
        assert_eq!(
            state.preferences.clipboard,
            crate::preferences::ClipboardMode::Native
        );
        assert!(state.preferences_draft.is_none());
        let notice = |state: &AppState| state.status.as_ref().unwrap().message.key;
        assert_eq!(notice(&state), "tui.notice.preferences_saved");

        // A new language applies at the next start, and the notice says so.
        update(&mut state, Action::OpenOverlay(Overlay::Preferences));
        state.form_row = 0;
        update(&mut state, Action::FormChange);
        update(&mut state, Action::DialogMove(1));
        update(&mut state, Action::DialogConfirm);
        update(&mut state, Action::PreferencesSaved(None));
        assert_eq!(state.preferences.language(), "pt-BR");
        assert_eq!(notice(&state), "tui.notice.language_next_start");
    }

    #[test]
    fn a_search_during_a_run_keeps_the_run_messages() {
        let mut state = state();
        let run = state.begin_task(TaskKind::Run);
        let first_search = state.begin_task(TaskKind::Search);
        let second_search = state.begin_task(TaskKind::Search);

        // The old search is ignored, and the run still applies.
        let stale = update(
            &mut state,
            Action::Task {
                kind: TaskKind::Search,
                generation: first_search,
                event: TaskEvent::Completed(Some(Message::new("tui.notice.stale", Vec::new()))),
            },
        );
        assert!(!stale.changed);
        assert!(state.status.is_none());

        let run_done = update(
            &mut state,
            Action::Task {
                kind: TaskKind::Run,
                generation: run,
                event: TaskEvent::Completed(Some(Message::new("tui.notice.run", Vec::new()))),
            },
        );
        assert!(run_done.changed);
        assert!(state.accepts(TaskKind::Search, second_search));
    }

    fn workspace_state() -> (tempfile::TempDir, AppState) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("opencollection.yml"), "info:\n  name: S\n").unwrap();
        let collection = apiman_core::collection::Collection::scan(
            dir.path(),
            &apiman_core::collection::PathAccess::default(),
        )
        .unwrap();
        let mut state = AppState::new(Preferences::default());
        state.workspace = Some(Workspace::new(std::sync::Arc::new(collection), None));
        (dir, state)
    }

    #[test]
    fn a_file_action_without_a_workspace_starts_nothing() {
        let mut state = AppState::new(Preferences::default());
        let result = update(&mut state, Action::Files(Operation::Scan));
        assert!(result.effects.is_empty());
        assert!(!state.busy);
    }

    #[test]
    fn a_file_action_starts_one_job_and_marks_the_state_busy() {
        let (_dir, mut state) = workspace_state();
        let result = update(&mut state, Action::Files(Operation::Scan));
        assert_eq!(result.effects.len(), 1);
        assert!(state.busy);
        let Effect::Files(job) = &result.effects[0] else {
            panic!("not a file job");
        };
        assert!(state.accepts(TaskKind::Scan, job.generation));
    }

    #[test]
    fn a_second_file_action_while_busy_is_refused() {
        let (_dir, mut state) = workspace_state();
        update(&mut state, Action::Files(Operation::Scan));
        let result = update(&mut state, Action::Files(Operation::Scan));
        assert!(result.effects.is_empty());
        let status = state.status.as_ref().expect("a status message");
        assert_eq!(status.message.key, "tui.error.busy");
    }

    #[test]
    fn a_scan_result_replaces_the_index_and_clears_busy() {
        let (dir, mut state) = workspace_state();
        let result = update(&mut state, Action::Files(Operation::Scan));
        let Effect::Files(job) = result.effects[0].clone() else {
            panic!("not a file job");
        };
        std::fs::write(dir.path().join("new.yml"), "").unwrap();
        let fresh = apiman_core::collection::Collection::scan(
            dir.path(),
            &apiman_core::collection::PathAccess::default(),
        )
        .unwrap();
        let fresh = std::sync::Arc::new(fresh);
        let before = std::sync::Arc::clone(&state.workspace.as_ref().unwrap().collection);
        let applied = update(
            &mut state,
            Action::Task {
                kind: TaskKind::Scan,
                generation: job.generation,
                event: TaskEvent::Scanned {
                    collection: std::sync::Arc::clone(&fresh),
                    duration_ms: 1,
                },
            },
        );
        assert!(applied.changed);
        assert!(!state.busy);
        let now = &state.workspace.as_ref().unwrap().collection;
        assert!(std::sync::Arc::ptr_eq(now, &fresh));
        assert!(!std::sync::Arc::ptr_eq(now, &before));
    }

    #[test]
    fn an_older_file_result_is_ignored() {
        let (_dir, mut state) = workspace_state();
        let first = state.begin_task(TaskKind::FileChange);
        let _second = state.begin_task(TaskKind::FileChange);
        let stale = update(
            &mut state,
            Action::Task {
                kind: TaskKind::FileChange,
                generation: first,
                event: TaskEvent::Failed {
                    operation: "delete",
                    message: Message::new("error.file.not_found", Vec::new()),
                },
            },
        );
        assert!(!stale.changed);
        assert!(state.status.is_none());
    }
}
