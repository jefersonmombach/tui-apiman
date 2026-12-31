//! The state of the workspace (data-model.md).

use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::Collection;
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::Message;

use super::dialog::{Choice, Dialog};
use super::editor::OpenRequest;
use super::tree::TreeState;
use crate::input::text_input::TextInput;
use apiman_core::redact::Redactor;

use crate::log::{Level, Logger};
use crate::paths::UserDirs;
use crate::preferences::Preferences;

/// The panel that has the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Focus {
    Tree,
    Editor,
    Response,
    Git,
}

impl Focus {
    /// The panel after this one. The order is the order of the keys.
    pub fn next(self) -> Self {
        match self {
            Self::Tree => Self::Editor,
            Self::Editor => Self::Response,
            Self::Response => Self::Git,
            Self::Git => Self::Tree,
        }
    }

    /// The panel before this one.
    pub fn previous(self) -> Self {
        match self {
            Self::Tree => Self::Git,
            Self::Editor => Self::Tree,
            Self::Response => Self::Editor,
            Self::Git => Self::Response,
        }
    }
}

/// A window that receives all input while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Help,
    EnvironmentSelector,
    Preferences,
    LogViewer,
    NameInput,
    PathInput,
    Confirmation,
}

/// The kinds of background tasks. Each kind has its own generation number (R3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskKind {
    Open,
    FileChange,
    Scan,
    Redactor,
    RowIndex,
    Search,
    Run,
    Git,
}

impl TaskKind {
    /// All kinds, in the order of their index.
    pub const ALL: [Self; 8] = [
        Self::Open,
        Self::FileChange,
        Self::Scan,
        Self::Redactor,
        Self::RowIndex,
        Self::Search,
        Self::Run,
        Self::Git,
    ];

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|kind| *kind == self)
            .unwrap_or_default()
    }
}

/// The last message for the user. The message is translated when it is drawn.
#[derive(Clone, Debug)]
pub struct Status {
    pub level: Level,
    pub message: Message,
}

/// An open collection. The state of one collection stays here until the user changes it.
#[derive(Debug)]
pub struct Workspace {
    /// The shared collection. A reload replaces it.
    pub collection: Arc<Collection>,
    /// The selected environment. `None` means that no environment is selected.
    pub environment: Option<String>,

    /// The tree of the collection. It is built again after each scan.
    pub tree: TreeState,
    /// The request in the editor, if one is open.
    pub open: Option<OpenRequest>,
}

impl Workspace {
    /// A workspace for a scanned collection, with the tree built from its index.
    pub fn new(collection: Arc<Collection>, environment: Option<String>) -> Self {
        let tree = TreeState::new(collection.items());
        Self {
            collection,
            environment,
            tree,
            open: None,
        }
    }

    /// Opens or closes a folder of the tree, and rebuilds the rows.
    pub fn set_folder_open(&mut self, path: &std::path::Path, open: bool) {
        let path = path.to_path_buf();
        if self.tree.set_open(&path, open) {
            let collection = Arc::clone(&self.collection);
            self.tree.rebuild(collection.items());
        }
    }

    /// Shows a new scan. The expanded folders and the selection stay where they can.
    pub fn replace(&mut self, collection: Arc<Collection>) {
        self.tree.rebuild(collection.items());
        self.collection = collection;
    }
}

/// The state of the whole application.
#[derive(Debug)]
pub struct AppState {
    /// `None` when no collection is open.
    pub workspace: Option<Workspace>,
    pub focus: Focus,
    /// The window that receives all input while it is open.
    pub overlay: Option<Overlay>,
    pub status: Option<Status>,
    pub preferences: Preferences,
    /// The one item whose secrets are visible, by its relative path.
    pub revealed: Option<PathBuf>,
    /// True when the open request turns off the TLS check. The status bar shows the warning.
    pub tls_check_off: bool,
    /// True while an operation runs. The event loop then ticks the animation timer.
    pub busy: bool,
    /// Set when the user chooses to quit while a Git action runs: the exit follows the action.
    pub quit_after_git: bool,
    /// The open dialog. It is set only while `overlay` is `Confirmation`.
    pub dialog: Option<Dialog>,
    /// The choice of the last dialog that the user confirmed.
    pub dialog_result: Option<Choice>,
    /// The preferences being edited in the form. It is kept only while the form is open.
    pub preferences_draft: Option<crate::preferences::Preferences>,
    /// The row with the focus in the preferences form.
    pub form_row: usize,
    /// The log entries in RAM, for the log viewer.
    pub logger: Logger,
    /// The text of the path prompt, while it is open.
    pub path_input: Option<TextInput>,
    /// The name prompt of a create or a rename, while it is open.
    pub name_draft: Option<super::manage::NameDraft>,
    /// The item that a confirmed delete removes, while the job runs.
    pub pending_delete: Option<PathBuf>,
    /// The choices of the environment selector: no environment first, then the names.
    pub environment_choices: Vec<Option<String>>,
    /// The row of the environment selector under the cursor.
    pub environment_cursor: usize,
    /// Masks the secrets of the open session in every text that the screen shows.
    pub redactor: Redactor,
    /// The protocols of the engine. The editor reads the descriptors from it, and nothing else
    /// reads it.
    pub registry: Arc<ExecutorRegistry>,
    /// The run in progress. The engine thread has the session and the store during it.
    pub run: Option<super::runs::RunState>,
    /// The responses of the last run. `None` during a run and before the first one.
    pub results: Option<super::responses::ResponseStore>,
    /// The values that the runs of this session share. It is given to the engine thread for a run.
    pub session: apiman_engine::session::RunSession,
    /// The response panel, while a result is on show.
    pub response: Option<super::response_view::ResponseView>,
    /// The first row of the help overlay that is shown.
    pub help_scroll: usize,
    /// The Git panel, while it is open.
    pub git: Option<super::git::GitPanel>,
    /// The clipboard facts of this process, read once at the start (R11).
    pub clipboard_env: crate::clipboard::Environment,
    generations: [u64; TaskKind::ALL.len()],
}

impl AppState {
    /// The state before a collection opens.
    pub fn new(preferences: Preferences) -> Self {
        Self {
            registry: Arc::new(ExecutorRegistry::new()),
            workspace: None,
            focus: Focus::Tree,
            overlay: None,
            status: None,
            preferences,
            revealed: None,
            tls_check_off: false,
            busy: false,
            quit_after_git: false,
            dialog: None,
            dialog_result: None,
            preferences_draft: None,
            form_row: 0,
            logger: Logger::new(&UserDirs::default()),
            path_input: None,
            name_draft: None,
            pending_delete: None,
            environment_choices: Vec::new(),
            environment_cursor: 0,
            redactor: Redactor::new(
                std::iter::empty::<&str>(),
                std::iter::empty::<&str>(),
                std::iter::empty::<&str>(),
            ),
            run: None,
            results: None,
            session: apiman_engine::session::RunSession::default(),
            response: None,
            help_scroll: 0,
            git: None,
            clipboard_env: crate::clipboard::Environment::default(),
            generations: [0; TaskKind::ALL.len()],
        }
    }

    /// Starts a task of this kind. Its messages carry the returned number. A message with an
    /// older number of the same kind is ignored, and the other kinds are not affected.
    pub fn begin_task(&mut self, kind: TaskKind) -> u64 {
        let slot = &mut self.generations[kind.index()];
        *slot += 1;
        *slot
    }

    /// True when the number is the current one of its kind.
    pub fn accepts(&self, kind: TaskKind, generation: u64) -> bool {
        self.generations[kind.index()] == generation
    }

    /// Replaces the status message.
    pub fn set_status(&mut self, level: Level, message: Message) {
        self.status = Some(Status { level, message });
    }
}
