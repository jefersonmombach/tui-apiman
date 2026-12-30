//! The update function. It is the only place where the state changes (R3).

use crate::log::Level;

use super::action::{Action, Effect, TaskEvent};
use super::state::AppState;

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
            result.changed = state.overlay.take().is_some();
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
    use crate::app::{AppState, Focus, Overlay, TaskKind};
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
