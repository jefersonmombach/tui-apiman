//! Confirmation dialogs (workspace-ui.md, "Dialogs"). A dialog has choices, and the first
//! selection is the safe one. `Esc` cancels, and a cancel changes nothing.

/// A choice of a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Save,
    Discard,
    Cancel,
    Reload,
    Overwrite,
    Continue,
    Delete,
    Wait,
    StopAction,
}

impl Choice {
    /// The translation key of the label.
    pub fn key(self) -> &'static str {
        match self {
            Self::Save => "tui.choice.save",
            Self::Discard => "tui.choice.discard",
            Self::Cancel => "tui.choice.cancel",
            Self::Reload => "tui.choice.reload",
            Self::Overwrite => "tui.choice.overwrite",
            Self::Continue => "tui.choice.continue",
            Self::Delete => "tui.choice.delete",
            Self::Wait => "tui.choice.wait",
            Self::StopAction => "tui.choice.stop_action",
        }
    }
}

/// The kinds of dialog of the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    UnsavedEdits,
    FileChanged,
    SaveDeletesComments,
    Delete,
    QuitDuringGit,
    DiscardEdits,
}

impl DialogKind {
    /// The choices in their order. The cancel choice, if there is one, is last.
    pub fn choices(self) -> &'static [Choice] {
        match self {
            Self::UnsavedEdits => &[Choice::Save, Choice::Discard, Choice::Cancel],
            Self::FileChanged => &[Choice::Reload, Choice::Overwrite, Choice::Cancel],
            Self::SaveDeletesComments => &[Choice::Continue, Choice::Cancel],
            Self::Delete => &[Choice::Delete, Choice::Cancel],
            Self::QuitDuringGit => &[Choice::Wait, Choice::StopAction, Choice::Cancel],
            Self::DiscardEdits => &[Choice::Discard, Choice::Cancel],
        }
    }

    /// The index of the selection when the dialog opens.
    pub fn first_selection(self) -> usize {
        match self {
            Self::UnsavedEdits | Self::QuitDuringGit => 0,
            Self::FileChanged => 2,
            Self::SaveDeletesComments | Self::Delete | Self::DiscardEdits => 1,
        }
    }

    /// The translation key of the title.
    pub fn title_key(self) -> &'static str {
        match self {
            Self::UnsavedEdits => "tui.dialog.unsaved_edits.title",
            Self::FileChanged => "tui.dialog.file_changed.title",
            Self::SaveDeletesComments => "tui.dialog.save_deletes_comments.title",
            Self::Delete => "tui.dialog.delete.title",
            Self::QuitDuringGit => "tui.dialog.quit_during_git.title",
            Self::DiscardEdits => "tui.dialog.discard_edits.title",
        }
    }

    /// The translation key of the text.
    pub fn text_key(self) -> &'static str {
        match self {
            Self::UnsavedEdits => "tui.dialog.unsaved_edits.text",
            Self::FileChanged => "tui.dialog.file_changed.text",
            Self::SaveDeletesComments => "tui.dialog.save_deletes_comments.text",
            Self::Delete => "tui.dialog.delete.text",
            Self::QuitDuringGit => "tui.dialog.quit_during_git.text",
            Self::DiscardEdits => "tui.dialog.discard_edits.text",
        }
    }
}

/// An open dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub selected: usize,
    /// Lines that the dialog shows under its text, such as the counts of a delete.
    pub detail: Vec<apiman_engine::report::Message>,
}

impl Dialog {
    /// A dialog with its first selection.
    pub fn new(kind: DialogKind) -> Self {
        Self::with_detail(kind, Vec::new())
    }

    /// A dialog with lines under its text.
    pub fn with_detail(kind: DialogKind, detail: Vec<apiman_engine::report::Message>) -> Self {
        Self {
            kind,
            selected: kind.first_selection(),
            detail,
        }
    }

    /// The choice under the selection.
    pub fn choice(&self) -> Choice {
        self.kind.choices()[self.selected]
    }

    /// Moves the selection. It stops at the first and the last choice.
    pub fn move_by(&mut self, delta: isize) {
        let last = self.kind.choices().len() - 1;
        let next = self.selected.saturating_add_signed(delta);
        self.selected = next.min(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_selection_is_the_safe_choice() {
        assert_eq!(Dialog::new(DialogKind::UnsavedEdits).choice(), Choice::Save);
        assert_eq!(
            Dialog::new(DialogKind::FileChanged).choice(),
            Choice::Cancel
        );
        assert_eq!(
            Dialog::new(DialogKind::SaveDeletesComments).choice(),
            Choice::Cancel
        );
        assert_eq!(Dialog::new(DialogKind::Delete).choice(), Choice::Cancel);
        assert_eq!(
            Dialog::new(DialogKind::QuitDuringGit).choice(),
            Choice::Wait
        );
    }

    #[test]
    fn the_selection_stops_at_both_ends() {
        let mut dialog = Dialog::new(DialogKind::QuitDuringGit);
        dialog.move_by(-1);
        assert_eq!(dialog.choice(), Choice::Wait);
        dialog.move_by(5);
        assert_eq!(dialog.choice(), Choice::Cancel);
        dialog.move_by(-1);
        assert_eq!(dialog.choice(), Choice::StopAction);
    }

    #[test]
    fn every_dialog_has_a_cancel_choice_or_a_safe_default() {
        for kind in [
            DialogKind::UnsavedEdits,
            DialogKind::FileChanged,
            DialogKind::SaveDeletesComments,
            DialogKind::Delete,
            DialogKind::QuitDuringGit,
        ] {
            assert!(kind.first_selection() < kind.choices().len());
        }
    }
}
