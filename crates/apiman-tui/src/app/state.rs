//! The state of the workspace (data-model.md).

use std::path::PathBuf;
use std::sync::Arc;

use apiman_core::collection::{Collection, WriteOptions};
use apiman_engine::options::RunOptions;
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

/// What the last frame showed of each scrolling area. The render fills it, and the loop copies it
/// here. `update` can then move by a page and stop at the last row, and the next frame starts at
/// the same row. A height of 0 means that no frame was drawn yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ViewRows {
    /// The heights of the areas.
    pub tree: usize,
    pub editor: usize,
    pub response: usize,
    pub diff: usize,
    pub help: usize,
    pub log: usize,
    /// The height of the address in the sign-in dialog, and its number of rows.
    pub sign_in: usize,
    pub sign_in_total: usize,
    /// The columns for the text of a response row.
    pub response_width: usize,
    /// The columns of the diff.
    pub diff_width: usize,
    /// The number of rows of the help list.
    pub help_total: usize,
    /// The first visible rows of the lists that follow their selection.
    pub tree_top: usize,
    pub editor_top: usize,
    pub response_top: usize,
    pub git_top: usize,
}

impl ViewRows {
    /// The rows of one page: the height of the area, or 10 before the first frame.
    pub fn page(height: usize) -> isize {
        match height {
            0 => 10,
            height => height.saturating_sub(1).max(1) as isize,
        }
    }

    /// The first row at the end of a list, so that its last row is the last one of the area.
    pub fn last_top(total: usize, height: usize) -> usize {
        match height {
            0 => usize::MAX,
            height => total.saturating_sub(height),
        }
    }
}

/// The first row of a list with a selection. The list stays where it was, and it moves only as far
/// as needed to keep the selection visible.
pub fn window_start(selected: usize, top: usize, total: usize, height: usize) -> usize {
    let start = if selected < top {
        selected
    } else if selected >= top + height {
        selected + 1 - height
    } else {
        top
    };
    start.min(total.saturating_sub(height))
}

/// A window that receives all input while it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Help,
    EnvironmentSelector,
    /// The values of a choice of the editor.
    ChoiceList,
    Preferences,
    LogViewer,
    NameInput,
    PathInput,
    Confirmation,
    SignIn,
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
    Copy,
    /// The effective authorization of the open item.
    Authorization,
    /// A token action.
    Token,
}

impl TaskKind {
    /// All kinds, in the order of their index.
    pub const ALL: [Self; 11] = [
        Self::Open,
        Self::FileChange,
        Self::Scan,
        Self::Redactor,
        Self::RowIndex,
        Self::Search,
        Self::Run,
        Self::Git,
        Self::Copy,
        Self::Authorization,
        Self::Token,
    ];

    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|kind| *kind == self)
            .unwrap_or_default()
    }
}

/// The kinds of work that another operation can refuse (FR-101).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// The start of a run. A pull or a token action refuses it.
    Run,
    /// A create, a rename, or a delete. A run or a pull refuses it.
    Change,
    /// A change of the environment. A run, a pull, or a token action refuses it.
    Environment,
    /// A reload or a different collection. A run, a token action, or each Git action refuses it.
    Reload,
    /// A new token or a refresh of it. A run or a different token action refuses it.
    Token,
}

/// A write that waits for the permission to delete comments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommentLoss {
    /// The save of the open item. The comments are in the collection file.
    CollectionFile,
    /// A rename or a delete.
    Operation(crate::tasks::Operation),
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
    /// True while a job reads or changes the files of the collection. Only one runs at a time, so
    /// two writes never overlap. A run and a Git action have their own fields.
    pub busy: bool,
    /// The permissions of the last save. A dialog adds one and keeps the others.
    pub save_options: WriteOptions,
    /// The same permissions for the collection file, which has the prefixes of the tokens.
    pub collection_save_options: WriteOptions,
    /// What the dialog about deleted comments continues. `None` is the save of the open item.
    pub comment_loss: Option<CommentLoss>,
    /// The start flags. The workspace changes only the environment, the RAM limit, and `temp_dir`
    /// (FR-053).
    pub options: RunOptions,
    /// The action that waits for the answer of the prompt for unsaved edits (FR-014, FR-086).
    pub waiting: Option<super::action::Action>,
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
    /// The list of the values of a choice, while it is open.
    pub choices: Option<super::choices::ChoiceList>,
    /// The row of the environment selector under the cursor.
    pub environment_cursor: usize,
    /// Masks the secrets of the open session in every text that the screen shows.
    pub redactor: Redactor,
    /// True when the secrets can have changed. The loop then builds the redactor again in a task.
    pub redactor_stale: bool,
    /// The protocols of the engine. The editor reads the descriptors from it, and nothing else
    /// reads it.
    pub registry: Arc<ExecutorRegistry>,
    /// The token of the open item.
    pub token: super::token::TokenPanel,
    /// The sign-in that waits for the user. A run or a token action started it.
    pub sign_in: Option<super::sign_in::SignInAttempt>,
    /// The memory use of the process, for the status bar.
    pub memory: crate::memory::MemoryIndicator,
    /// The run in progress. The engine thread has the store during it.
    pub run: Option<super::runs::RunState>,
    /// The responses of the last run. `None` during a run and before the first one.
    pub results: Option<super::responses::ResponseStore>,
    /// The values that the runs of this session share. A run gets a copy and gives back a new one.
    /// Both have the same tokens, so the token section also works during a run.
    pub session: apiman_engine::session::RunSession,
    /// The response panel, while a result is on show.
    pub response: Option<super::response_view::ResponseView>,
    /// The first row of the help overlay that is shown.
    pub help_scroll: usize,
    /// The entries between the last visible entry of the log viewer and the newest one.
    pub log_scroll: usize,
    /// The rows of the last frame.
    pub view: ViewRows,
    /// The Git panel, while it is open.
    pub git: Option<super::git::GitPanel>,
    /// The Git action that runs. It continues when the panel closes.
    pub git_action: Option<super::git::ActiveAction>,
    /// The commit message of a panel that was closed.
    pub git_message: Option<TextInput>,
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
            save_options: WriteOptions::default(),
            collection_save_options: WriteOptions::default(),
            comment_loss: None,
            options: RunOptions::default(),
            waiting: None,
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
            choices: None,
            redactor: Redactor::new(
                std::iter::empty::<&str>(),
                std::iter::empty::<&str>(),
                std::iter::empty::<&str>(),
            ),
            redactor_stale: true,
            token: super::token::TokenPanel::default(),
            sign_in: None,
            memory: crate::memory::MemoryIndicator::default(),
            run: None,
            results: None,
            session: apiman_engine::session::RunSession::default(),
            response: None,
            help_scroll: 0,
            log_scroll: 0,
            view: ViewRows::default(),
            git: None,
            git_action: None,
            git_message: None,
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

    /// The options of the next run: the start flags with the environment of the workspace.
    pub fn run_options(&self) -> RunOptions {
        RunOptions {
            environment: self.workspace.as_ref().and_then(|w| w.environment.clone()),
            ..self.options.clone()
        }
    }

    /// True while an operation runs that the user waits for. The loop then ticks the timer.
    pub fn working(&self) -> bool {
        self.busy || self.run.is_some() || super::git::action_running(self)
    }

    /// The notice for an action that cannot start now, or `None` when it can (FR-101). A file job
    /// ends in a moment, so its notice is short.
    pub fn refusal(&self, work: Work) -> Option<Message> {
        let key = if self.busy {
            "tui.error.busy"
        } else if self.run.is_some() && work != Work::Run {
            "tui.notice.refused_run"
        } else if self.token.active.is_some() && work != Work::Change {
            "tui.notice.refused_token"
        } else if (super::git::pulling(self) && work != Work::Token)
            || (work == Work::Reload && super::git::action_running(self))
        {
            "tui.notice.refused_git"
        } else {
            return None;
        };
        Some(Message::new(key, Vec::new()))
    }

    /// The panels on the screen, in the order of the keys. The Git panel covers the request and the
    /// response, and a hidden tree has no focus.
    fn panels(&self) -> Vec<Focus> {
        let tree = self.workspace.as_ref().is_none_or(|w| w.tree.visible);
        let mut panels = Vec::with_capacity(3);
        if tree {
            panels.push(Focus::Tree);
        }
        if self.git.is_some() {
            panels.push(Focus::Git);
        } else {
            panels.extend([Focus::Editor, Focus::Response]);
        }
        panels
    }

    /// Moves the focus to the next or the previous panel of the screen.
    pub fn move_focus(&mut self, delta: isize) {
        let panels = self.panels();
        let count = panels.len() as isize;
        self.focus = match panels.iter().position(|panel| *panel == self.focus) {
            Some(index) => panels[(index as isize + delta).rem_euclid(count) as usize],
            None => panels[0],
        };
    }

    /// Forgets the captured values, the cookies, and the secrets of the session (FR-072).
    pub fn clear_session(&mut self) {
        self.session.clear();
        self.registry.clear_sessions();
        self.redactor_stale = true;
        self.token.stale = true;
    }

    /// Replaces the status message.
    pub fn set_status(&mut self, level: Level, message: Message) {
        self.status = Some(Status { level, message });
    }
}
