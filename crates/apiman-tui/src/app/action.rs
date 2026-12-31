//! Actions (inputs of `update`) and effects (outputs that the runtime runs).

use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, RequestDocument};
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
    /// A change of the files, or a new scan of them.
    Files(crate::tasks::Operation),
    /// Opens the request at this relative path in the editor.
    OpenRequest(PathBuf),
    /// Moves the tree selection by some rows.
    TreeMove(isize),
    TreeHome,
    TreeEnd,
    /// Opens the selected request, or opens or closes the selected folder.
    TreeActivate,
    /// Opens (`true`) or closes (`false`) the selected folder.
    TreeSetOpen(bool),
    /// Changes the width of the tree by some columns.
    TreeResize(i16),
    /// Shows or hides the tree.
    ToggleTree,
    /// Opens the find box of the tree.
    FindOpen,
    /// An edit of the text that has the focus.
    Text(TextEdit),
    /// Ends the text that has the focus, as the Enter key does in a single-line field.
    TextConfirm,
    /// Moves to the previous or the next tab of the editor.
    TabMove(isize),
    /// Moves the cursor of the editor: an entry of a list, or else a field.
    EditorMove(isize),
    /// Edits the field under the cursor: a text, a choice, a toggle, or an entry value.
    EditorActivate,
    /// Changes the field under the cursor without a text: a choice, a toggle, or an entry.
    EditorChange,
    /// Adds an entry to the list under the cursor.
    EditorAdd,
    /// Removes the selected entry of the list under the cursor.
    EditorRemove,
    /// Clears the choice under the cursor when it has a clear path.
    EditorClear,
    /// Discards the unsaved edits, after a confirmation.
    EditorDiscard,
    /// Saves the open request. A running edit is written first.
    Save,
    /// Reads the collection again and keeps the selection, the folders, and the edits.
    Reload,
    /// Opens the prompt for the folder of another collection.
    OpenCollection,
    /// Opens the prompt for a new request in the selected folder.
    NewRequest,
    /// Opens the prompt for a new folder in the selected folder.
    NewFolder,
    /// Opens the prompt to rename the selected item.
    RenameItem,
    /// Opens the confirmation to delete the selected item.
    DeleteItem,
    /// Opens the environment selector. The names are read by a job.
    OpenEnvironment,
    /// Shows or hides the secrets of the open request (F7).
    Reveal,
    /// Sends the open request with its unsaved edits. It writes no file (F5).
    Send,
    /// Runs the selected folder or request, or the whole collection (F6).
    Run,
    /// Cancels the run in progress (Ctrl+C). The completed steps keep their results.
    CancelRun,
    /// A message of a background task. Its generation number decides whether it applies.
    Task {
        kind: TaskKind,
        generation: u64,
        event: TaskEvent,
    },
}

/// An edit of a text field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextEdit {
    Insert(char),
    Paste(String),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}

/// Why a save did not write the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveFailure {
    /// The file changed on disk after it was read. The user reloads or overwrites it (FR-064).
    Conflict,
    /// The save would delete comments. The user continues or cancels (FR-065).
    CommentLoss,
    /// Any other failure, with its message.
    Other(Message),
}

/// A message of a background task.
#[derive(Clone, Debug)]
pub enum TaskEvent {
    /// The task ended. A message, if there is one, becomes the status.
    Completed(Option<Message>),
    /// The collection was read again. The tree shows this index.
    Scanned {
        collection: Arc<Collection>,
        duration_ms: u128,
    },
    /// The request was read, and the editor shows it.
    Opened {
        path: PathBuf,
        document: Box<RequestDocument>,
    },
    /// The names of the environments of the collection.
    Environments { names: Vec<String> },
    /// A message of the run: the total steps, or a step that ended.
    RunEvent(apiman_engine::event::RunEvent),
    /// The run ended. Its session and results come back with the message.
    RunFinished(super::runs::RunDone),
    /// The item was renamed. An open request is moved to the new path, and its edits stay.
    Renamed {
        collection: Arc<Collection>,
        from: PathBuf,
        to: PathBuf,
        document: Option<Box<RequestDocument>>,
    },
    /// The request was written. The editor keeps the saved document.
    Saved {
        path: PathBuf,
        document: Box<RequestDocument>,
    },
    /// The write did not happen. The failure says what the user can do next.
    SaveFailed(SaveFailure),
    /// The job failed. The message becomes the status, and the log records the operation.
    Failed {
        operation: &'static str,
        message: Message,
    },
}

/// Work that `update` asks the runtime to do. `update` itself does none of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Leave the workspace and restore the terminal.
    Quit,
    /// Write the preferences to their file. The runtime answers with `PreferencesSaved`.
    SavePreferences(Preferences),
    /// Run a file job on the blocking pool. Its answer is an `Action::Task`.
    Files(crate::tasks::FileJob),
    /// Write the open request on the blocking pool. The runtime copies the document from the
    /// editor when it runs the effect.
    Save(crate::tasks::SaveRequest),
    /// Read a request on the blocking pool. Its answer is an `Action::Task`.
    Open(crate::tasks::OpenJob),
    /// Start a run on its own thread. Its messages are `Action::Task` values.
    Run(super::runs::RunStart),
}
