//! Actions (inputs of `update`) and effects (outputs that the runtime runs).

use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, RequestDocument};
use apiman_engine::report::Message;
use apiman_engine::runner::AuthView;

use super::Slot;
use super::dialog::DialogKind;
use super::document::OpenDocument;
use super::state::{Focus, Overlay, TaskKind};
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
    /// The 2-second timer. It causes a frame only when a visible text changes.
    Tick,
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
    /// Opens the settings of the folder at this relative path. An empty path is the collection.
    OpenSettings(PathBuf),
    /// Opens the settings of the selected folder.
    FolderSettings,
    /// Opens the settings of the collection.
    CollectionSettings,
    /// Gets, refreshes, or clears the token of the open item.
    Token(super::token::TokenButton),
    /// A click on a button of the token section.
    TokenClick(super::token::TokenButton),
    /// Copies the full sign-in address.
    SignInCopy,
    /// Gives the pasted callback or code to the sign-in.
    SignInConfirm,
    /// Cancels the sign-in.
    SignInCancel,
    /// Scrolls the sign-in address by some rows.
    SignInScroll(isize),
    /// Moves the tree selection by some rows.
    TreeMove(isize),
    /// Moves the tree selection by some pages.
    TreePage(isize),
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
    /// Moves the cursor of the editor by some rows: the fields, the entries of a list, and the lines
    /// of a text.
    EditorMove(isize),
    /// Moves the cursor of the editor by some pages.
    EditorPage(isize),
    /// Moves to the choice, the name, or the value of the selected list entry.
    EditorPart(isize),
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
    /// Opens the prompt for the folder of a new collection.
    NewCollection,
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
    /// Moves to the previous or the next tab of the response panel.
    ResponseTab(isize),
    /// Moves the response list cursor, the selected row of a tab, or the top of the response text.
    /// Left or right in the response: a wide text moves, and else the tab changes.
    ResponseSide(isize),
    ResponseMove(isize),
    /// Moves the body by a page.
    ResponsePage(isize),
    /// Shows or hides the list of results of the run.
    ResponseList,
    /// Opens the result under the cursor of the list.
    ResponseOpen,
    /// Switches the body between the raw view and the formatted view (`v`).
    ResponseMode,
    /// Opens the search box of the response body (`/`).
    ResponseSearch,
    /// Copies the selected value, header, or full body (`y`).
    Copy,
    /// Copies the visible rows of the response body (`Y`).
    CopyRows,
    /// Opens the selected multiline text in the external editor (Ctrl+E).
    ExternalEdit,
    /// Opens or closes the Git panel (Ctrl+G).
    GitToggle,
    /// Reads the status again (`r` in the panel).
    GitRefresh,
    /// Moves the selection of the file list by some rows.
    GitMove(isize),
    /// Selects a row of the file list, as a click does.
    GitSelect(usize),
    /// Stages the selected file, or unstages it (`s`).
    GitStage,
    /// Starts the edit of the commit message (`c`).
    GitEdit,
    /// Creates the commit with the message (F10).
    GitCommit,
    /// Pulls the remote branch (`p`).
    GitPull,
    /// Pushes the current branch (`P`).
    GitPush,
    /// Scrolls the diff by some rows.
    GitScroll(isize),
    /// Moves a wide diff to the left or to the right.
    GitSide(isize),
    /// Scrolls the diff by some pages.
    GitPage(isize),
    /// The external editor ended. The text is the new value, or the error leaves the old one.
    ExternalEdited {
        path: String,
        outcome: Result<String, crate::external_editor::EditorError>,
    },
    /// Moves to the next or the previous match (`n` and `N`).
    ResponseMatch(isize),
    /// Scrolls the help overlay or the log viewer by some rows.
    HelpMove(isize),
    /// Scrolls the help overlay or the log viewer by some pages.
    HelpPage(isize),
    /// Moves the focus to a panel, as a click on it does.
    FocusPanel(Focus),
    /// Selects the row of the collection tree, and opens it or opens and closes it as Enter does.
    TreeClick(usize),
    /// Chooses the tab of the response panel at this position.
    ResponseTabAt(usize),
    /// Moves to the first row of the response.
    ResponseHome,
    /// Moves to the last row of the response. In a large body, a task finds it.
    ResponseEnd,
    /// Selects the row of the response panel at this position: a result, a header, or a test. A
    /// result opens.
    ResponseRow(usize),
    /// Chooses the button of the dialog at this position, and does what its key does.
    DialogChoose(usize),
    /// Chooses a field of the open request, or a row below it, and starts its edit as Enter does.
    EditorClick {
        field: usize,
        entry: Option<usize>,
        part: super::editor::EntryPart,
    },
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
    Up,
    Down,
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
    /// The prefix of the token needs a write of this collection file, which would delete comments.
    CollectionCommentLoss(PathBuf),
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
    /// The item was read, and the editor shows it.
    Opened {
        path: PathBuf,
        document: OpenDocument,
        /// The prefix of the token in the collection file, if it has one for this item.
        prefix: Option<String>,
    },
    /// The names of the environments of the collection.
    Environments { names: Vec<String> },
    /// A message of the run: the total steps, or a step that ended.
    RunEvent(apiman_engine::event::RunEvent),
    /// The run ended. Its session and results come back with the message.
    RunFinished(super::runs::RunDone),
    /// A window of the response body is loaded.
    Loaded(Box<crate::tasks::viewer::Loaded>),
    /// A Git action ended, with the status after it.
    GitFinished(Box<crate::tasks::git::GitOutcome>),
    /// The redactor of the session was built again.
    Redactor(Box<apiman_core::redact::Redactor>),
    /// The text of a full body is read, and it goes to the clipboard.
    CopyReady(super::Slot<Result<super::copy::Copied, &'static str>>),
    /// The search has passed this many bytes.
    SearchProgress(u64),
    /// The search ended. `None` means it was cancelled.
    SearchFinished(Option<crate::viewer::search::Found>),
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
        document: OpenDocument,
        /// The prefix of the token that the save wrote.
        prefix: Option<String>,
        /// A new scan, when the save changed the settings of a folder or of the collection.
        collection: Option<Arc<Collection>>,
    },
    /// A rename or a delete would delete the comments of the collection file. The operation has the
    /// permission for it.
    CommentLoss {
        operation: crate::tasks::Operation,
        file: PathBuf,
    },
    /// The effective authorization of the item at the path.
    Authorization {
        path: PathBuf,
        view: Result<AuthView, Message>,
    },
    /// The authorizer of a run or of a token action needs the user.
    SignIn(super::sign_in::SignInEvent),
    /// A token action ended.
    TokenFinished(Box<super::token::TokenDone>),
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
    /// Reads a body that is on disk, and then copies it.
    ReadCopy(Slot<super::copy::CopyJob>),
    /// Writes the text to the clipboard between two frames.
    Clipboard(crate::clipboard::Copy),
    /// Runs the external editor with the terminal in its normal mode.
    External(crate::external_editor::ExternalEdit),
    /// Runs one Git action on the blocking pool.
    Git(Slot<crate::tasks::git::GitJob>),
    /// Read a window of a response body on the blocking pool.
    Load(super::slot::Slot<crate::tasks::viewer::LoadJob>),
    /// Get or refresh a token on the engine thread.
    Token(Slot<super::token::TokenJob>),
    /// Search a response body on the blocking pool.
    Search(super::slot::Slot<crate::tasks::viewer::SearchJob>),
}
