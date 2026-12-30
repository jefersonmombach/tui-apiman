//! Actions (inputs of `update`) and effects (outputs that the runtime runs).

use apiman_engine::report::Message;

use super::dialog::DialogKind;
use super::state::{Overlay, TaskKind};
use crate::preferences::Preferences;

/// Something that the user or a background task did.
#[derive(Clone, Debug)]
pub enum Action {
    /// The user asks to leave the workspace.
    Quit,
    /// The focus moves to the next panel.
    NextPanel,
    /// The focus moves to the previous panel.
    PreviousPanel,
    /// The terminal changed its size, so the next frame is new.
    Resize,
    /// The open window closes. A dialog closes without a choice, which is a cancel.
    CloseOverlay,
    /// A window opens. A dialog uses `OpenDialog` instead.
    OpenOverlay(Overlay),
    /// A dialog opens with its first selection.
    OpenDialog(DialogKind),
    /// The selection of the dialog moves by this many choices.
    DialogMove(isize),
    /// The dialog ends with the selected choice.
    DialogConfirm,
    /// The focus of the preferences form moves by this many rows.
    FormMove(isize),
    /// The value of the focused row of the form changes.
    FormChange,
    /// The draft of the form is saved.
    FormSave,
    /// The result of a save. `None` means success, and `Some` is the message of a failure.
    PreferencesSaved(Option<Message>),
    /// A message of a background task. Its generation number decides whether it applies.
    Task {
        kind: TaskKind,
        generation: u64,
        event: TaskEvent,
    },
}

/// A message of a background task.
#[derive(Clone, Debug)]
pub enum TaskEvent {
    /// The task ended. A message, if there is one, becomes the status.
    Completed(Option<Message>),
}

/// Work that `update` asks the runtime to do. `update` itself does none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Leave the workspace and restore the terminal.
    Quit,
    /// Write the preferences to their file. The runtime answers with `PreferencesSaved`.
    SavePreferences(Preferences),
}
