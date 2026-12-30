//! Input: conversion of terminal events, and routing to a command or to text (R10, FR-068).

pub mod keys;

use crossterm::event::{Event, KeyEventKind};

use crate::app::{Action, Overlay};
use keys::{Command, Context};

/// An input of the user, after the conversion of the terminal event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A key press with its code and modifiers.
    Key(crossterm::event::KeyCode, crossterm::event::KeyModifiers),
    /// A bracketed paste. It is text, and it never starts a command.
    Paste(String),
    /// The terminal changed its size.
    Resize,
    /// A mouse event. The mouse module reads it.
    Mouse(crossterm::event::MouseEvent),
}

/// The result of routing one input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Routed<'a> {
    Command(Command),
    Text(&'a str),
    Mouse(crossterm::event::MouseEvent),
    Ignored,
}

/// Converts a terminal event. A key release has no input.
pub fn convert(event: Event) -> Option<Input> {
    match event {
        Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
            Some(Input::Key(key.code, key.modifiers))
        }
        Event::Key(_) => None,
        Event::Paste(text) => Some(Input::Paste(text)),
        Event::Resize(_, _) => Some(Input::Resize),
        Event::Mouse(mouse) => Some(Input::Mouse(mouse)),
        _ => None,
    }
}

/// Routes one input. `contexts` lists the contexts that are active, the most specific first.
pub fn route<'a>(input: &'a Input, contexts: &[Context]) -> Routed<'a> {
    match input {
        Input::Key(code, modifiers) => match keys::find(*code, *modifiers, contexts) {
            Some(command) => Routed::Command(command),
            None => Routed::Ignored,
        },
        Input::Paste(text) => {
            if contexts.contains(&Context::TextField) {
                Routed::Text(text)
            } else {
                Routed::Ignored
            }
        }
        Input::Resize => Routed::Ignored,
        Input::Mouse(mouse) => Routed::Mouse(*mouse),
    }
}

impl Command {
    /// The action that the command starts.
    pub fn action(self) -> Action {
        match self {
            Self::Quit => Action::Quit,
            Self::NextPanel => Action::NextPanel,
            Self::PreviousPanel => Action::PreviousPanel,
            Self::CloseOverlay => Action::CloseOverlay,
            Self::OpenHelp => Action::OpenOverlay(Overlay::Help),
            Self::OpenLog => Action::OpenOverlay(Overlay::LogViewer),
            Self::OpenPreferences => Action::OpenOverlay(Overlay::Preferences),
            Self::DialogPrevious => Action::DialogMove(-1),
            Self::DialogNext => Action::DialogMove(1),
            Self::DialogConfirm => Action::DialogConfirm,
            Self::FormPrevious => Action::FormMove(-1),
            Self::FormNext => Action::FormMove(1),
            Self::FormChange => Action::FormChange,
            Self::FormSave => Action::FormSave,
        }
    }
}

#[cfg(test)]
mod tests {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};

    use super::*;
    use crate::app::Focus;

    fn key(code: KeyCode, modifiers: KeyModifiers, kind: KeyEventKind) -> Event {
        Event::Key(KeyEvent {
            code,
            modifiers,
            kind,
            state: KeyEventState::NONE,
        })
    }

    #[test]
    fn a_release_is_not_an_input() {
        let release = key(
            KeyCode::Char('a'),
            KeyModifiers::NONE,
            KeyEventKind::Release,
        );
        assert_eq!(convert(release), None);
        let press = key(KeyCode::Char('a'), KeyModifiers::NONE, KeyEventKind::Press);
        assert_eq!(
            convert(press),
            Some(Input::Key(KeyCode::Char('a'), KeyModifiers::NONE))
        );
    }

    #[test]
    fn a_paste_is_text_only_in_a_text_field() {
        let input = Input::Paste("ab\ncd".into());
        assert_eq!(route(&input, &[Context::TextField]), Routed::Text("ab\ncd"));
        assert_eq!(route(&input, &[Context::Outside]), Routed::Ignored);
        assert_eq!(
            route(&input, &[Context::Panel(Focus::Tree), Context::Global]),
            Routed::Ignored
        );
    }

    #[test]
    fn a_global_key_works_in_a_text_field() {
        let quit = Input::Key(KeyCode::Char('q'), KeyModifiers::CONTROL);
        let routed = route(&quit, &[Context::TextField, Context::Global]);
        assert_eq!(routed, Routed::Command(Command::Quit));
        assert!(matches!(routed_action(routed), Some(Action::Quit)));
    }

    fn routed_action(routed: Routed<'_>) -> Option<Action> {
        match routed {
            Routed::Command(command) => Some(command.action()),
            _ => None,
        }
    }

    #[test]
    fn a_plain_letter_does_nothing_in_the_global_context() {
        let letter = Input::Key(KeyCode::Char('x'), KeyModifiers::NONE);
        assert_eq!(route(&letter, &[Context::Global]), Routed::Ignored);
    }
}
