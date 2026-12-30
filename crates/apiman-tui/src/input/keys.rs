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
];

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
