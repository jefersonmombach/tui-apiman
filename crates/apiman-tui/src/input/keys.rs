//! The key table: one row for each key, context, and command (R10, FR-027). The input, the
//! help overlay, and the keyboard test all read this table.

use crossterm::event::{KeyCode, KeyModifiers};

use crate::app::Focus;

/// A command of the user. Its keys are in `BINDINGS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Quit,
    NextPanel,
    PreviousPanel,
    CloseOverlay,
    OpenHelp,
    OpenLog,
    OpenPreferences,
    DialogPrevious,
    DialogNext,
    DialogConfirm,
    FormPrevious,
    FormNext,
    FormChange,
    FormSave,
}

/// Where a key works.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Context {
    /// Every context, including text fields.
    Global,
    /// Everywhere except inside a text field.
    Outside,
    /// The panel with the focus.
    Panel(Focus),
    /// An open dialog.
    Dialog,
    /// The preferences form.
    Form,
    /// A single-line or multiline text field.
    TextField,
}

/// One row of the key table.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
    pub context: Context,
    pub command: Command,
    /// The translation key of the command in the help overlay.
    pub help_key: &'static str,
}

/// The key table. Each (key, context) pair appears at most once.
pub const BINDINGS: &[Binding] = &[
    Binding {
        code: KeyCode::Char('q'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Global,
        command: Command::Quit,
        help_key: "tui.action.quit",
    },
    Binding {
        code: KeyCode::Tab,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::NextPanel,
        help_key: "tui.action.next_panel",
    },
    Binding {
        code: KeyCode::BackTab,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::PreviousPanel,
        help_key: "tui.action.previous_panel",
    },
    Binding {
        code: KeyCode::Esc,
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::CloseOverlay,
        help_key: "tui.action.close_overlay",
    },
    Binding {
        code: KeyCode::F(1),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenHelp,
        help_key: "tui.action.help",
    },
    Binding {
        code: KeyCode::F(8),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenLog,
        help_key: "tui.action.log",
    },
    Binding {
        code: KeyCode::F(9),
        modifiers: KeyModifiers::NONE,
        context: Context::Global,
        command: Command::OpenPreferences,
        help_key: "tui.action.preferences",
    },
    Binding {
        code: KeyCode::Left,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogPrevious,
        help_key: "tui.action.dialog_previous",
    },
    Binding {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogNext,
        help_key: "tui.action.dialog_next",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Dialog,
        command: Command::DialogConfirm,
        help_key: "tui.action.dialog_confirm",
    },
    Binding {
        code: KeyCode::Up,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormPrevious,
        help_key: "tui.action.form_previous",
    },
    Binding {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormNext,
        help_key: "tui.action.form_next",
    },
    Binding {
        code: KeyCode::Enter,
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormChange,
        help_key: "tui.action.form_change",
    },
    Binding {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        context: Context::Form,
        command: Command::FormChange,
        help_key: "tui.action.form_change",
    },
    Binding {
        code: KeyCode::Char('s'),
        modifiers: KeyModifiers::CONTROL,
        context: Context::Form,
        command: Command::FormSave,
        help_key: "tui.action.form_save",
    },
];

/// The text of a key for the help list, for example `Ctrl+S` or `F5`.
pub fn label(code: KeyCode, modifiers: KeyModifiers) -> String {
    let base = match code {
        KeyCode::Char(' ') => "Space".to_owned(),
        KeyCode::Char(character) => character.to_ascii_uppercase().to_string(),
        KeyCode::F(number) => format!("F{number}"),
        KeyCode::Esc => "Esc".to_owned(),
        KeyCode::Enter => "Enter".to_owned(),
        KeyCode::Tab => "Tab".to_owned(),
        KeyCode::BackTab => "Shift+Tab".to_owned(),
        KeyCode::Left => "Left".to_owned(),
        KeyCode::Right => "Right".to_owned(),
        KeyCode::Up => "Up".to_owned(),
        KeyCode::Down => "Down".to_owned(),
        other => format!("{other:?}"),
    };
    if modifiers.contains(KeyModifiers::CONTROL) {
        format!("Ctrl+{base}")
    } else {
        base
    }
}

/// The command of a key in one of the contexts. The contexts are tried in order.
pub fn find(code: KeyCode, modifiers: KeyModifiers, contexts: &[Context]) -> Option<Command> {
    contexts.iter().find_map(|context| {
        BINDINGS
            .iter()
            .find(|binding| {
                binding.context == *context
                    && binding.code == code
                    && binding.modifiers == modifiers
            })
            .map(|binding| binding.command)
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn no_context_has_the_same_key_two_times() {
        let mut seen = HashSet::new();
        for binding in BINDINGS {
            let key = (binding.code, binding.modifiers, binding.context);
            assert!(seen.insert(key), "{key:?}");
        }
    }

    #[test]
    fn every_help_key_is_a_translation_key() {
        for binding in BINDINGS {
            assert!(
                binding.help_key.starts_with("tui.action."),
                "{}",
                binding.help_key
            );
        }
    }

    #[test]
    fn the_first_matching_context_wins() {
        let global = find(
            KeyCode::Esc,
            KeyModifiers::NONE,
            &[Context::Dialog, Context::Global],
        );
        assert_eq!(global, Some(Command::CloseOverlay));
        assert_eq!(
            find(KeyCode::Char('x'), KeyModifiers::NONE, &[Context::Global]),
            None
        );
    }
}
