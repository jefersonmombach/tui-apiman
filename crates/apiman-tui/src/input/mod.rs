//! Input: conversion of terminal events, and routing to a command or to text (R10, FR-068).

pub mod keys;
pub mod mouse;
pub mod text_input;

use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers};

use crate::app::TextEdit;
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
    /// A paste into a text field.
    Text(&'a str),
    /// A typed character in a text field.
    Character(char),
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
            None => match code {
                KeyCode::Char(character)
                    if contexts.contains(&Context::TextField)
                        && (*modifiers == KeyModifiers::NONE
                            || *modifiers == KeyModifiers::SHIFT) =>
                {
                    Routed::Character(*character)
                }
                _ => Routed::Ignored,
            },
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
            Self::DialogMove(delta) => Action::DialogMove(delta),
            Self::DialogConfirm => Action::DialogConfirm,
            Self::FormPrevious => Action::FormMove(-1),
            Self::FormNext => Action::FormMove(1),
            Self::FormMove(delta) => Action::FormMove(delta),
            Self::FormChange => Action::FormChange,
            Self::FormSave => Action::FormSave,
            Self::ToggleTree => Action::ToggleTree,
            Self::TreeUp => Action::TreeMove(-1),
            Self::TreeDown => Action::TreeMove(1),
            Self::TreePage(delta) => Action::TreePage(delta),
            Self::TreeHome => Action::TreeHome,
            Self::TreeEnd => Action::TreeEnd,
            Self::TreeActivate => Action::TreeActivate,
            Self::TreeCollapse => Action::TreeSetOpen(false),
            Self::TreeExpand => Action::TreeSetOpen(true),
            Self::TreeNarrow => Action::TreeResize(-2),
            Self::TreeWiden => Action::TreeResize(2),
            Self::TreeFind => Action::FindOpen,
            Self::TextBackspace => Action::Text(TextEdit::Backspace),
            Self::TextDelete => Action::Text(TextEdit::Delete),
            Self::TextLeft => Action::Text(TextEdit::Left),
            Self::TextRight => Action::Text(TextEdit::Right),
            Self::TextHome => Action::Text(TextEdit::Home),
            Self::TextEnd => Action::Text(TextEdit::End),
            Self::TextUp => Action::Text(TextEdit::Up),
            Self::TextDown => Action::Text(TextEdit::Down),
            Self::TextTab => Action::Text(TextEdit::Insert('\t')),
            Self::TextConfirm => Action::TextConfirm,
            Self::TabPrevious => Action::TabMove(-1),
            Self::TabNext => Action::TabMove(1),
            Self::EditorMove(delta) => Action::EditorMove(delta),
            Self::EditorPage(delta) => Action::EditorPage(delta),
            Self::EditorPart(delta) => Action::EditorPart(delta),
            Self::EditorActivate => Action::EditorActivate,
            Self::EditorChange => Action::EditorChange,
            Self::EditorAdd => Action::EditorAdd,
            Self::EditorRemove => Action::EditorRemove,
            Self::EditorClear => Action::EditorClear,
            Self::EditorDiscard => Action::EditorDiscard,
            Self::Save => Action::Save,
            Self::Reload => Action::Reload,
            Self::OpenCollection => Action::OpenCollection,
            Self::NewCollection => Action::NewCollection,
            Self::NewRequest => Action::NewRequest,
            Self::NewFolder => Action::NewFolder,
            Self::RenameItem => Action::RenameItem,
            Self::DeleteItem => Action::DeleteItem,
            Self::Environment => Action::OpenEnvironment,
            Self::Reveal => Action::Reveal,
            Self::ResponseTab(delta) => Action::ResponseTab(delta),
            Self::ResponseSide(delta) => Action::ResponseSide(delta),
            Self::ResponseMove(delta) => Action::ResponseMove(delta),
            Self::ResponsePage(delta) => Action::ResponsePage(delta),
            Self::ResponseList => Action::ResponseList,
            Self::ResponseOpen => Action::ResponseOpen,
            Self::ResponseMode => Action::ResponseMode,
            Self::ResponseSearch => Action::ResponseSearch,
            Self::ResponseMatch(delta) => Action::ResponseMatch(delta),
            Self::ResponseHome => Action::ResponseHome,
            Self::ResponseEnd => Action::ResponseEnd,
            Self::HelpMove(delta) => Action::HelpMove(delta),
            Self::HelpPage(delta) => Action::HelpPage(delta),
            Self::Copy => Action::Copy,
            Self::CopyRows => Action::CopyRows,
            Self::ExternalEdit => Action::ExternalEdit,
            Self::GitToggle => Action::GitToggle,
            Self::GitRefresh => Action::GitRefresh,
            Self::GitMove(delta) => Action::GitMove(delta),
            Self::GitSide(delta) => Action::GitSide(delta),
            Self::GitPage(delta) => Action::GitPage(delta),
            Self::GitStage => Action::GitStage,
            Self::GitEdit => Action::GitEdit,
            Self::GitCommit => Action::GitCommit,
            Self::GitPull => Action::GitPull,
            Self::GitPush => Action::GitPush,
            Self::FolderSettings => Action::FolderSettings,
            Self::CollectionSettings => Action::CollectionSettings,
            Self::SignInCopy => Action::SignInCopy,
            Self::SignInConfirm => Action::SignInConfirm,
            Self::SignInCancel => Action::SignInCancel,
            Self::SignInScroll(delta) => Action::SignInScroll(delta),
            Self::Token(button) => Action::Token(button),
            Self::Send => Action::Send,
            Self::Run => Action::Run,
            Self::CancelRun => Action::CancelRun,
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
