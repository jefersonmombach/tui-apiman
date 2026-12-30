//! The update function. It is the only place where the state changes (R3).

use apiman_engine::report::Message;

use super::action::{Action, Effect, TaskEvent};
use super::dialog::Dialog;
use super::state::{AppState, Overlay};
use crate::log::Level;
use crate::preferences::FORM_ROWS;

/// The result of one update: the effects for the runtime, and whether a new frame is needed.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub effects: Vec<Effect>,
    /// True when the screen shows something different now.
    pub changed: bool,
}

/// Applies one action to the state. It does no input, no output, and no waiting.
pub fn update(state: &mut AppState, action: Action) -> Update {
    let mut result = Update::default();
    match action {
        Action::Quit => result.effects.push(Effect::Quit),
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
            result.changed = state.overlay.is_some();
            state.dialog = None;
            state.overlay = None;
            state.preferences_draft = None;
        }
        Action::OpenOverlay(overlay) => {
            if overlay == Overlay::Preferences {
                state.preferences_draft = Some(state.preferences.clone());
                state.form_row = 0;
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
                state.dialog_result = Some(dialog.choice());
                state.overlay = None;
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
            if let Some(draft) = state.preferences_draft.take() {
                state.preferences = draft;
            }
            state.overlay = None;
            state.set_status(
                Level::Info,
                Message::new("tui.notice.preferences_saved", Vec::new()),
            );
            result.changed = true;
        }
        Action::PreferencesSaved(Some(message)) => {
            // The form stays open, so the user can try again.
            state.set_status(Level::Error, message);
            result.changed = true;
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
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use apiman_engine::report::Message;

    use super::*;
    use crate::app::{AppState, DialogKind, Focus, Overlay, TaskKind};
    use crate::preferences::Preferences;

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
}
