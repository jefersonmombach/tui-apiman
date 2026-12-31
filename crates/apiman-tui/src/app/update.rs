//! The update function. It is the only place where the state changes (R3).

use apiman_engine::report::Message;

use super::action::{Action, Effect, SaveFailure, TaskEvent, TextEdit};
use super::collection;
use super::dialog::{Choice, Dialog, DialogKind};
use super::editor::OpenRequest;
use super::manage;
use super::save::literal_secret;
use super::state::{AppState, Focus, Overlay, TaskKind};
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
    let result = apply_action(state, action);
    sync_reveal(state);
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
    match action {
        Action::Quit if super::git::action_running(state) => {
            // The user chooses between waiting for the Git action, stopping it, or staying (FR-086).
            state.dialog = Some(super::dialog::Dialog::new(
                super::dialog::DialogKind::QuitDuringGit,
            ));
            state.overlay = Some(Overlay::Confirmation);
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
            // Ctrl+C stops a search that the response panel runs first. Otherwise it stops the run.
            let stopped_search = state.focus == Focus::Response
                && super::response_view::cancel_search(state, &mut result);
            // The Git action of the panel stops next, then the run (FR-085).
            let stopped_git = !stopped_search
                && state.focus == Focus::Git
                && super::git::cancel(state, &mut result);
            if !stopped_search && !stopped_git {
                super::runs::cancel(state, &mut result);
            }
        }
        Action::ResponseTab(delta) => super::response_view::tab(state, &mut result, delta),
        Action::ResponseMove(delta) => super::response_view::move_by(state, &mut result, delta),
        Action::ResponsePage(delta) => super::response_view::page(state, &mut result, delta),
        Action::ResponseList => super::response_view::toggle_list(state, &mut result),
        Action::ResponseOpen => super::response_view::open_list_entry(state, &mut result),
        Action::ResponseMode => super::response_view::toggle_mode(state, &mut result),
        Action::ResponseSearch => super::response_view::search_open(state, &mut result),
        Action::ResponseMatch(delta) => {
            super::response_view::search_match(state, &mut result, delta)
        }
        Action::FocusPanel(panel) => {
            state.focus = panel;
            result.changed = true;
        }
        Action::TreeClick(index) => {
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
            super::response_view::tab_at(state, &mut result, position);
        }
        Action::EditorClick(index) => {
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) {
                open.field = index;
                open.list_entry = None;
                state.focus = Focus::Editor;
                result.changed = true;
                let activated = update(state, Action::EditorActivate);
                result.effects.extend(activated.effects);
            }
        }
        Action::DialogChoose(position) => {
            if state.overlay == Some(Overlay::Confirmation)
                && let Some(dialog) = state.dialog.as_mut()
            {
                dialog.selected = position.min(dialog.kind.choices().len() - 1);
                let confirmed = update(state, Action::DialogConfirm);
                result.effects.extend(confirmed.effects);
                result.changed = true;
            }
        }
        Action::Copy => super::copy::copy_selected(state, &mut result),
        Action::CopyRows => super::copy::copy_rows(state, &mut result),
        Action::ExternalEdit => external_edit(state, &mut result),
        Action::ExternalEdited { path, outcome } => {
            apply_external(state, &path, outcome);
            result.changed = true;
        }
        Action::HelpMove(delta) => {
            // The draw keeps the scroll inside the rows, because only it knows the height.
            state.help_scroll = state.help_scroll.saturating_add_signed(delta);
            result.changed = true;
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
        Action::GitToggle => super::git::toggle(state, &mut result),
        Action::GitRefresh => super::git::refresh(state, &mut result),
        Action::GitMove(delta) => super::git::move_by(state, &mut result, delta),
        Action::GitSelect(index) => super::git::select(state, &mut result, index),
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
        Action::NextPanel => {
            state.focus = state.focus.next();
            result.changed = true;
        }
        Action::PreviousPanel => {
            state.focus = state.focus.previous();
            result.changed = true;
        }
        Action::Resize => result.changed = true,
        Action::CloseOverlay => {
            // Escape closes the find box first, then ends an edit, so the overlay stays open.
            let finding = state
                .workspace
                .as_mut()
                .and_then(|workspace| workspace.tree.find.take())
                .is_some();
            let editing = !finding
                && state
                    .workspace
                    .as_mut()
                    .and_then(|workspace| workspace.open.as_mut())
                    .and_then(|open| open.input.take())
                    .is_some();
            if finding || editing {
                result.changed = true;
            } else {
                result.changed = state.overlay.is_some();
                // Escape on the delete dialog cancels the delete, so the path is forgotten.
                if state.dialog.as_ref().map(|dialog| dialog.kind) == Some(DialogKind::Delete) {
                    state.pending_delete = None;
                }
                state.dialog = None;
                state.overlay = None;
                state.path_input = None;
                state.name_draft = None;
                state.preferences_draft = None;
            }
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
                        let inner = update(state, Action::OpenRequest(row.path));
                        result.effects.extend(inner.effects);
                        result.changed |= inner.changed;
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
                state.focus = Focus::Editor;
            }
        }
        Action::FindOpen => {
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.tree.find = Some(TextInput::new(true, false));
                state.focus = Focus::Tree;
                result.changed = true;
            }
        }
        Action::NewRequest => manage::new_request(state, &mut result),
        Action::NewFolder => manage::new_folder(state, &mut result),
        Action::RenameItem => manage::rename(state, &mut result),
        Action::DeleteItem => manage::delete(state, &mut result),
        Action::OpenEnvironment => {
            result.changed = true;
            if state.busy {
                state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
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
            }
        }
        Action::Reload => {
            let inner = update(state, Action::Files(Operation::Scan));
            result.effects.extend(inner.effects);
            result.changed = true;
        }
        Action::OpenCollection => {
            collection::open_prompt(state);
            result.changed = true;
        }
        Action::Text(edit) if state.overlay == Some(Overlay::NameInput) => {
            if let Some(draft) = state.name_draft.as_mut() {
                apply_edit(&mut draft.input, edit);
                result.changed = true;
            }
        }
        Action::DialogMove(delta) if state.overlay == Some(Overlay::EnvironmentSelector) => {
            let last = state.environment_choices.len().saturating_sub(1) as isize;
            let next = (state.environment_cursor as isize + delta).clamp(0, last);
            state.environment_cursor = next as usize;
            result.changed = true;
        }
        Action::DialogConfirm if state.overlay == Some(Overlay::EnvironmentSelector) => {
            // The chosen environment replaces the old one. The sessions of the old environment
            // are cleared when sessions exist (US3).
            let choice = state
                .environment_choices
                .get(state.environment_cursor)
                .cloned()
                .flatten();
            state.overlay = None;
            if let Some(workspace) = state.workspace.as_mut() {
                workspace.environment = choice;
            }
            result.changed = true;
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
                    workspace.tree.select_matching(&query);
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
                let outcome = edit_field(state, |open, field| {
                    if field.kind == FieldKind::MultilineText {
                        // Enter adds a line in a multiline field, and Escape ends the edit.
                        if let Some(input) = open.input.as_mut() {
                            input.insert('\n');
                        }
                        Ok(())
                    } else {
                        commit_edit(open, field)
                    }
                });
                settle(state, &mut result, outcome);
            }
        }
        Action::OpenOverlay(overlay) => {
            if overlay == Overlay::Preferences {
                state.preferences_draft = Some(state.preferences.clone());
                state.form_row = 0;
            }
            if overlay == Overlay::Help {
                state.help_scroll = 0;
            }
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
                let path = state
                    .workspace
                    .as_ref()
                    .and_then(|workspace| workspace.open.as_ref())
                    .map(|open| open.path.clone());
                match (dialog.kind, choice, path) {
                    (DialogKind::QuitDuringGit, Choice::Wait, _) => {
                        state.quit_after_git = true;
                    }
                    (DialogKind::QuitDuringGit, Choice::StopAction, _) => {
                        state.quit_after_git = true;
                        super::git::cancel(state, &mut result);
                    }
                    (
                        DialogKind::DiscardEdits | DialogKind::FileChanged,
                        Choice::Discard | Choice::Reload,
                        Some(path),
                    ) => {
                        // Discarding and reloading read the request again from the disk (FR-013).
                        let inner = update(state, Action::OpenRequest(path));
                        result.effects.extend(inner.effects);
                    }
                    (DialogKind::FileChanged, Choice::Overwrite, _) => {
                        let options = WriteOptions {
                            allow_comment_loss: false,
                            allow_overwrite: true,
                        };
                        start_save(state, &mut result, options);
                    }
                    (DialogKind::SaveDeletesComments, Choice::Continue, _) => {
                        let options = WriteOptions {
                            allow_comment_loss: true,
                            allow_overwrite: false,
                        };
                        start_save(state, &mut result, options);
                    }
                    (DialogKind::Delete, Choice::Delete, _) => {
                        manage::start_delete(state, &mut result);
                    }
                    (DialogKind::Delete, _, _) => state.pending_delete = None,
                    _ => {}
                }
            }
        }
        Action::TabMove(delta) => {
            let registry = Arc::clone(&state.registry);
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut())
                && let Some(descriptor) = registry.descriptor(&open.document.model().protocol)
            {
                open.move_tab(delta, descriptor.tabs().len());
                result.changed = true;
            }
        }
        Action::EditorMove(delta) => {
            let registry = Arc::clone(&state.registry);
            if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut())
                && let Some(descriptor) = registry.descriptor(&open.document.model().protocol)
            {
                let tabs = descriptor.tabs();
                let fields = open.visible_fields(tabs);
                let field = fields.get(open.field).copied();
                let entries = field
                    .filter(|field| field.kind == FieldKind::KeyValueList)
                    .map(|field| open.entries(field).len())
                    .unwrap_or(0);
                if entries > 0 {
                    let current = open.list_entry.unwrap_or(0);
                    open.list_entry = Some(step_index(current, delta, entries));
                } else {
                    open.list_entry = None;
                    open.move_field(delta, fields.len());
                }
                result.changed = true;
            }
        }
        Action::EditorActivate => {
            let outcome = edit_field(state, |open, field| match field.kind {
                FieldKind::Text | FieldKind::MultilineText => {
                    let single = field.kind == FieldKind::Text;
                    let text = open.text_of(field);
                    open.input = Some(TextInput::with_text(&text, single, field.secret));
                    Ok(())
                }
                FieldKind::Choice { options } => open.cycle_choice(field, options),
                FieldKind::Toggle => open.flip_toggle(field),
                FieldKind::KeyValueList => {
                    if let Some(index) = open.list_entry {
                        let text = open.entry_value(field, index);
                        open.input = Some(TextInput::with_text(&text, true, field.secret));
                    }
                    Ok(())
                }
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorChange => {
            let outcome = edit_field(state, |open, field| match field.kind {
                FieldKind::Toggle => open.flip_toggle(field),
                FieldKind::Choice { options } => open.cycle_choice(field, options),
                FieldKind::KeyValueList => match open.list_entry {
                    Some(index) => open.toggle_entry(field, index),
                    None => Ok(()),
                },
                FieldKind::Text | FieldKind::MultilineText => Ok(()),
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorAdd => {
            let outcome = edit_field(state, |open, field| {
                if field.kind == FieldKind::KeyValueList {
                    let index = open.add_entry(field)?;
                    open.list_entry = Some(index);
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorRemove => {
            let outcome = edit_field(state, |open, field| {
                if field.kind == FieldKind::KeyValueList
                    && let Some(index) = open.list_entry
                {
                    open.remove_entry(field, index)?;
                    let left = open.entries(field).len();
                    open.list_entry = (left > 0).then(|| index.min(left - 1));
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::EditorClear => {
            let outcome = edit_field(state, |open, field| {
                if let FieldKind::Choice { .. } = field.kind {
                    open.clear_choice(field)?;
                }
                Ok(())
            });
            settle(state, &mut result, outcome);
        }
        Action::Save => {
            if state.overlay.is_none() {
                // A running edit is written first, so the save has the value that the user sees.
                let outcome = edit_field(state, |open, field| {
                    if open.input.is_some() {
                        commit_edit(open, field)
                    } else {
                        Ok(())
                    }
                });
                match outcome {
                    Ok(()) => start_save(state, &mut result, WriteOptions::default()),
                    Err(error) => settle(state, &mut result, Err(error)),
                }
            }
        }
        Action::EditorDiscard => {
            let modified = state
                .workspace
                .as_ref()
                .and_then(|workspace| workspace.open.as_ref())
                .is_some_and(OpenRequest::modified);
            if modified {
                state.dialog = Some(Dialog::new(DialogKind::DiscardEdits));
                state.overlay = Some(Overlay::Confirmation);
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
        Action::FormChange => {
            if let Some(draft) = state.preferences_draft.as_mut() {
                draft.change(state.form_row);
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
        Action::OpenRequest(path) => {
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
                    }));
                }
                result.changed = true;
            }
        }
        Action::Files(operation) => {
            let location = state.workspace.as_ref().map(|workspace| {
                (
                    workspace.collection.root().to_path_buf(),
                    workspace.collection.access().clone(),
                )
            });
            if let Some((root, access)) = location {
                if state.busy {
                    // One file job at a time, so two writes never overlap (FR-101).
                    state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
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
                    TaskEvent::Opened { path, document } => {
                        state.busy = false;
                        let registry = std::sync::Arc::clone(&state.registry);
                        let protocol = document.model().protocol.clone();
                        if registry.descriptor(&protocol).is_none() {
                            // Without a descriptor the editor has no fields to show (FR-011).
                            state.set_status(
                                Level::Info,
                                Message::new("tui.notice.no_descriptor", Vec::new()),
                            );
                        }
                        if let Some(workspace) = state.workspace.as_mut() {
                            workspace.open = Some(OpenRequest::new(path, *document));
                        }
                        state.focus = Focus::Editor;
                        result.changed = true;
                    }
                    TaskEvent::Saved { path, document } => {
                        state.busy = false;
                        if let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut())
                            && open.path == path
                        {
                            open.document = *document;
                        }
                        state.set_status(Level::Info, Message::new("tui.notice.saved", Vec::new()));
                        result.changed = true;
                    }
                    TaskEvent::SaveFailed(failure) => {
                        state.busy = false;
                        match failure {
                            SaveFailure::Conflict => open_dialog(state, DialogKind::FileChanged),
                            SaveFailure::CommentLoss => {
                                open_dialog(state, DialogKind::SaveDeletesComments)
                            }
                            SaveFailure::Other(message) => state.set_status(Level::Error, message),
                        }
                        result.changed = true;
                    }
                    TaskEvent::RunEvent(event) => {
                        super::runs::on_event(state, event);
                        result.changed = true;
                    }
                    TaskEvent::RunFinished(done) => {
                        super::runs::on_finished(state, done);
                        result.changed = true;
                        if state.results.is_some() {
                            super::response_view::open(state, 0, &mut result);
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
                        let previous = collection::root_of(state);
                        if let Some(workspace) = state.workspace.as_mut() {
                            workspace.replace(collection);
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
                        _ => {
                            if operation == "run" {
                                state.run = None;
                            }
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
fn apply_edit(field: &mut TextInput, edit: TextEdit) {
    match edit {
        TextEdit::Insert(character) => field.insert(character),
        TextEdit::Paste(text) => field.paste(&text),
        TextEdit::Backspace => field.backspace(),
        TextEdit::Delete => field.delete(),
        TextEdit::Left => field.left(),
        TextEdit::Right => field.right(),
        TextEdit::Home => field.home(),
        TextEdit::End => field.end(),
    }
}

/// Runs one edit on the field under the cursor of the open request. The field comes from the
/// descriptor of the protocol. Without an open request, or without a descriptor, nothing runs.
fn edit_field(
    state: &mut AppState,
    change: impl FnOnce(&mut OpenRequest, &FieldDescriptor) -> Result<(), CoreError>,
) -> Result<(), CoreError> {
    let registry = Arc::clone(&state.registry);
    let Some(open) = state.workspace.as_mut().and_then(|w| w.open.as_mut()) else {
        return Ok(());
    };
    let Some(descriptor) = registry.descriptor(&open.document.model().protocol) else {
        return Ok(());
    };
    let Some(field) = open.current_field(descriptor.tabs()).cloned() else {
        return Ok(());
    };
    change(open, &field)
}

/// Opens a confirmation dialog of the given kind.
fn open_dialog(state: &mut AppState, kind: DialogKind) {
    state.dialog = Some(Dialog::new(kind));
    state.overlay = Some(Overlay::Confirmation);
}

/// Starts a save of the open request, unless a check stops it (FR-111). The check runs first, so
/// a literal secret keeps the edits and shows the field name.
fn start_save(state: &mut AppState, result: &mut Update, options: WriteOptions) {
    result.changed = true;
    if state.busy {
        state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
        return;
    }
    let registry = Arc::clone(&state.registry);
    let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref()) else {
        return;
    };
    if !open.modified() {
        state.set_status(
            Level::Info,
            Message::new("tui.notice.unchanged", Vec::new()),
        );
        return;
    }
    let tabs = registry
        .descriptor(&open.document.model().protocol)
        .map_or(&[][..], |descriptor| descriptor.tabs());
    if let Some(name) = literal_secret(open, tabs, &state.redactor) {
        state.set_status(
            Level::Error,
            Message::new("tui.error.secret_literal", vec![("field", name)]),
        );
        return;
    }
    let generation = state.begin_task(TaskKind::FileChange);
    state.busy = true;
    result.effects.push(Effect::Save(SaveRequest {
        generation,
        options,
    }));
}

/// Ends an edit of a value and writes it to the document (FR-012). A failed write keeps the
/// edit, so the user can correct the value.
fn commit_edit(open: &mut OpenRequest, field: &FieldDescriptor) -> Result<(), CoreError> {
    let Some(input) = open.input.as_ref() else {
        return Ok(());
    };
    let text = input.text();
    match field.kind {
        FieldKind::Text | FieldKind::MultilineText => open.write_text(field.payload_path, &text)?,
        FieldKind::KeyValueList => {
            if let Some(index) = open.list_entry {
                open.set_entry_value(field, index, &text)?;
            }
        }
        _ => {}
    }
    open.input = None;
    Ok(())
}

/// Moves an index by a delta inside `0..count`, without leaving the range.
fn step_index(index: usize, delta: isize, count: usize) -> usize {
    index
        .saturating_add_signed(delta)
        .min(count.saturating_sub(1))
}

/// Shows the failure of an edit in the status bar. A failure leaves the state as it was.
fn settle(state: &mut AppState, result: &mut Update, outcome: Result<(), CoreError>) {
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
            let descriptor = registry.descriptor(&open.document.model().protocol)?;
            let fields = open.visible_fields(descriptor.tabs());
            let selected = fields
                .get(open.field)
                .copied()
                .filter(|field| field.kind == FieldKind::MultilineText);
            let field = selected.or_else(|| {
                fields
                    .iter()
                    .copied()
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
            let current = open
                .document
                .field(path)
                .and_then(|node| node.as_str())
                .unwrap_or("")
                .to_owned();
            if text == current {
                return;
            }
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

/// True while the search box of the response panel is open, so its keys edit the search text.
/// True while the commit message takes the typed text.
fn git_editing(state: &AppState) -> bool {
    state.git.as_ref().is_some_and(|panel| panel.editing)
}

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
        let order = [Focus::Editor, Focus::Response, Focus::Git, Focus::Tree];
        for expected in order {
            assert!(update(&mut state, Action::NextPanel).changed);
            assert_eq!(state.focus, expected);
        }
        update(&mut state, Action::PreviousPanel);
        assert_eq!(state.focus, Focus::Git);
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
