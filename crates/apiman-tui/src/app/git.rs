//! The state of the Git panel and its actions (US5, FR-035 to FR-041, FR-082 to FR-086, FR-101). The
//! commands run on the blocking pool (`tasks::git`). This module only decides what to start and
//! what the answer changes.

use std::path::PathBuf;

use apiman_core::git::{ChangeKind, GitCancel, GitStatus};
use apiman_engine::report::Message;

use super::Slot;
use super::action::Effect;
use super::state::{AppState, Focus, TaskKind};
use super::update::Update;
use crate::input::text_input::TextInput;
use crate::log::Level;
use crate::tasks::git::{GitJob, GitOp, GitOutcome};

/// The group of a file in the list. The order of the groups is the order of this enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Conflicted,
    Staged,
    Unstaged,
    Untracked,
}

/// One row of the file list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub group: Group,
    pub path: PathBuf,
    /// The old name of a staged rename.
    pub renamed_from: Option<PathBuf>,
}

/// Whether the repository can be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Unknown,
    Ready,
    NoRepository,
    NoGit,
}

/// The action that runs now. At most one runs (FR-085).
#[derive(Debug)]
pub struct ActiveAction {
    pub name: &'static str,
    pub cancel: GitCancel,
}

/// The panel. It is open while `AppState.git` holds it.
#[derive(Debug)]
pub struct GitPanel {
    pub availability: Availability,
    pub status: Option<GitStatus>,
    /// The position of the selected row in `entries`.
    pub selected: usize,
    pub diff: Option<String>,
    pub diff_top: usize,
    pub list_top: usize,
    /// The commit message. It stays after a failed commit.
    pub message: TextInput,
    /// True while the message takes the typed text.
    pub editing: bool,
    pub action: Option<ActiveAction>,
    /// The result of the last action, or its error.
    pub notice: Option<Message>,
}

impl GitPanel {
    fn new() -> Self {
        Self {
            availability: Availability::Unknown,
            status: None,
            selected: 0,
            diff: None,
            diff_top: 0,
            list_top: 0,
            message: TextInput::new(false, false),
            editing: false,
            action: None,
            notice: None,
        }
    }

    /// The rows of the file list, in the groups of FR-082.
    pub fn entries(&self) -> Vec<Entry> {
        let Some(status) = &self.status else {
            return Vec::new();
        };
        let mut entries = Vec::new();
        for path in &status.conflicted {
            entries.push(Entry {
                group: Group::Conflicted,
                path: path.clone(),
                renamed_from: None,
            });
        }
        for change in &status.staged {
            entries.push(Entry {
                group: Group::Staged,
                path: change.path.clone(),
                renamed_from: change.original_path.clone(),
            });
        }
        for change in &status.unstaged {
            entries.push(Entry {
                group: Group::Unstaged,
                path: change.path.clone(),
                renamed_from: None,
            });
        }
        for path in &status.untracked {
            entries.push(Entry {
                group: Group::Untracked,
                path: path.clone(),
                renamed_from: None,
            });
        }
        entries
    }

    /// The entry under the selection.
    pub fn selected_entry(&self) -> Option<Entry> {
        self.entries().into_iter().nth(self.selected)
    }
}

/// The translation key of the kind of a change, for the label of a row.
pub fn kind_label(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "tui.git.kind_added",
        ChangeKind::Modified => "tui.git.kind_modified",
        ChangeKind::Deleted => "tui.git.kind_deleted",
        ChangeKind::Renamed => "tui.git.kind_renamed",
        ChangeKind::Copied => "tui.git.kind_copied",
        ChangeKind::TypeChanged => "tui.git.kind_type_changed",
    }
}

/// Opens the panel, or closes it when it is open. Opening reads the status.
pub fn toggle(state: &mut AppState, result: &mut Update) {
    if state.git.is_some() {
        state.git = None;
        if state.focus == Focus::Git {
            state.focus = Focus::Editor;
        }
        result.changed = true;
        return;
    }
    state.git = Some(GitPanel::new());
    state.focus = Focus::Git;
    result.changed = true;
    start(state, result, GitOp::Refresh, "status");
}

/// Starts an action when no other background job runs. The answer comes as `GitFinished`.
fn start(state: &mut AppState, result: &mut Update, op: GitOp, name: &'static str) -> bool {
    if state.busy {
        state.set_status(Level::Warning, Message::new("tui.error.busy", Vec::new()));
        result.changed = true;
        return false;
    }
    let Some(root) = state
        .workspace
        .as_ref()
        .map(|workspace| workspace.collection.root().to_path_buf())
    else {
        return false;
    };
    let generation = state.begin_task(TaskKind::Git);
    let cancel = GitCancel::default();
    state.busy = true;
    if let Some(panel) = state.git.as_mut() {
        panel.action = Some(ActiveAction {
            name,
            cancel: cancel.clone(),
        });
        panel.notice = None;
    }
    result.changed = true;
    result.effects.push(Effect::Git(Slot::new(GitJob {
        generation,
        root,
        op,
        cancel,
    })));
    true
}

/// Refreshes the status.
pub fn refresh(state: &mut AppState, result: &mut Update) {
    start(state, result, GitOp::Refresh, "status");
}

/// Moves the selection by some rows, and reads the diff of the new file.
pub fn move_by(state: &mut AppState, result: &mut Update, delta: isize) {
    let Some(panel) = state.git.as_mut() else {
        return;
    };
    let count = panel.entries().len();
    if count == 0 {
        return;
    }
    let next = panel.selected.saturating_add_signed(delta).min(count - 1);
    select(state, result, next);
}

/// Selects a row of the list, as a click does.
pub fn select(state: &mut AppState, result: &mut Update, index: usize) {
    let Some(panel) = state.git.as_mut() else {
        return;
    };
    if index >= panel.entries().len() {
        return;
    }
    panel.selected = index;
    panel.diff = None;
    panel.diff_top = 0;
    result.changed = true;
    // The diff of a conflicted file is not shown. Its files need another tool (FR-036).
    let Some(entry) = state.git.as_ref().and_then(|panel| panel.selected_entry()) else {
        return;
    };
    if entry.group == Group::Conflicted {
        return;
    }
    let untracked = entry.group == Group::Untracked;
    // A diff is read-only, so it waits for a running action instead of refusing.
    if !state.busy {
        start(
            state,
            result,
            GitOp::Diff {
                path: entry.path,
                untracked,
            },
            "diff",
        );
    }
}

/// Scrolls the diff by some rows.
pub fn scroll_diff(state: &mut AppState, result: &mut Update, delta: isize) {
    if let Some(panel) = state.git.as_mut() {
        panel.diff_top = panel.diff_top.saturating_add_signed(delta);
        result.changed = true;
    }
}

/// Stages the selected file, or unstages it when it is staged.
pub fn toggle_stage(state: &mut AppState, result: &mut Update) {
    let Some(entry) = state.git.as_ref().and_then(|panel| panel.selected_entry()) else {
        return;
    };
    match entry.group {
        Group::Conflicted => {
            state.set_status(
                Level::Warning,
                Message::new("tui.notice.git_conflict", Vec::new()),
            );
            result.changed = true;
        }
        Group::Staged => {
            let mut paths = vec![entry.path];
            if let Some(old) = entry.renamed_from {
                paths.push(old);
            }
            start(state, result, GitOp::Unstage(paths), "reset");
        }
        Group::Unstaged | Group::Untracked => {
            start(state, result, GitOp::Stage(vec![entry.path]), "add");
        }
    }
}

/// Starts the edit of the commit message. Typed text goes to the message until `Esc`.
pub fn edit_message(state: &mut AppState, result: &mut Update) {
    if let Some(panel) = state.git.as_mut() {
        panel.editing = true;
        result.changed = true;
    }
}

/// Ends the edit of the message. True when there was an edit.
pub fn end_edit(state: &mut AppState, result: &mut Update) -> bool {
    match state.git.as_mut() {
        Some(panel) if panel.editing => {
            panel.editing = false;
            result.changed = true;
            true
        }
        _ => false,
    }
}

/// Creates the commit with the message.
pub fn commit(state: &mut AppState, result: &mut Update) {
    let Some(text) = state.git.as_ref().map(|panel| panel.message.text()) else {
        return;
    };
    if let Some(panel) = state.git.as_mut() {
        panel.editing = false;
    }
    start(state, result, GitOp::Commit(text), "commit");
}

/// Pulls the remote branch. A run, or an open request with unsaved edits, refuses it first (FR-086,
/// FR-101).
pub fn pull(state: &mut AppState, result: &mut Update) {
    if state.run.is_some() {
        notice(state, result, "tui.notice.git_refused_run");
        return;
    }
    let edited = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .is_some_and(|open| open.modified());
    if edited {
        notice(state, result, "tui.notice.git_unsaved");
        return;
    }
    start(state, result, GitOp::Pull, "pull");
}

/// Pushes the current branch.
pub fn push(state: &mut AppState, result: &mut Update) {
    start(state, result, GitOp::Push, "push");
}

/// True while an action of the panel runs.
pub fn action_running(state: &AppState) -> bool {
    state
        .git
        .as_ref()
        .is_some_and(|panel| panel.action.is_some())
}

/// Stops the action of the panel. True when an action was running.
pub fn cancel(state: &mut AppState, result: &mut Update) -> bool {
    let running = state.git.as_ref().and_then(|panel| panel.action.as_ref());
    match running {
        Some(action) => {
            action.cancel.cancel();
            result.changed = true;
            true
        }
        None => false,
    }
}

fn notice(state: &mut AppState, result: &mut Update, key: &'static str) {
    if let Some(panel) = state.git.as_mut() {
        panel.notice = Some(Message::new(key, Vec::new()));
    }
    state.set_status(Level::Warning, Message::new(key, Vec::new()));
    result.changed = true;
}

/// Puts the answer of an action in the panel. A pull reads the collection again, so the requests
/// show what the pull changed (FR-066).
pub fn on_finished(state: &mut AppState, result: &mut Update, outcome: GitOutcome) {
    state.busy = false;
    result.changed = true;
    // The user chose to quit after this action (FR-086), so the exit comes now.
    if std::mem::take(&mut state.quit_after_git) {
        result.effects.push(Effect::Quit);
    }
    let committed = outcome.committed();
    let pulled = outcome.pulled();
    let name = outcome.op.name();
    let Some(panel) = state.git.as_mut() else {
        return;
    };
    panel.action = None;
    match outcome.status {
        Ok(status) => {
            panel.availability = Availability::Ready;
            panel.status = Some(status);
            let count = panel.entries().len();
            if panel.selected >= count {
                panel.selected = count.saturating_sub(1);
            }
        }
        Err(message) => {
            panel.availability = match message.key {
                "error.git.not_a_repository" => Availability::NoRepository,
                "error.git.program_not_found" => Availability::NoGit,
                _ => panel.availability,
            };
        }
    }
    if let Some(text) = outcome.diff {
        panel.diff = Some(text);
        panel.diff_top = 0;
    }
    if committed {
        panel.message = TextInput::new(false, false);
    }
    match outcome.error {
        Some(error) => {
            panel.notice = Some(error.clone());
            state.set_status(Level::Error, error);
        }
        None => {
            let key = "tui.notice.git_done";
            let done = Message::new(key, vec![("command", name.to_owned())]);
            panel.notice = Some(done.clone());
            if !matches!(outcome.op, crate::tasks::git::GitOp::Diff { .. }) {
                state.set_status(Level::Info, done);
            }
        }
    }
    if pulled {
        let reloaded = super::update::update(state, super::action::Action::Reload);
        result.effects.extend(reloaded.effects);
    }
}
