//! The state of the Git panel and its actions (US5, FR-035 to FR-041, FR-082 to FR-086, FR-101). The
//! commands run on the blocking pool (`tasks::git`). This module only decides what to start and
//! what the answer changes.

use std::path::PathBuf;

use apiman_core::git::{ChangeKind, GitCancel, GitStatus};
use apiman_core::redact::Redactor;
use apiman_engine::report::Message;
use unicode_width::UnicodeWidthStr;

use super::action::{Action, Effect};
use super::state::{AppState, Focus, TaskKind, ViewRows};
use super::update::Update;
use super::{Slot, secrets};
use crate::input::text_input::TextInput;
use crate::log::Level;
use crate::tasks::Operation;
use crate::tasks::git::{GitJob, GitOp, GitOutcome};
use crate::text;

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
    /// True for the status and the diff. They change nothing, so a new action replaces them.
    pub read_only: bool,
}

impl Drop for ActiveAction {
    /// The process must not outlive the state, for example after a panic. A cancel after the end of
    /// the action has no effect.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// The panel. It is open while `AppState.git` holds it.
#[derive(Debug)]
pub struct GitPanel {
    pub availability: Availability,
    pub status: Option<GitStatus>,
    /// The position of the selected row in `entries`.
    pub selected: usize,
    pub diff: Option<String>,
    /// The number of rows of the diff.
    pub diff_rows: usize,
    pub diff_top: usize,
    /// The first visible column of the diff. The sign of a row always stays.
    pub diff_left: usize,
    /// The redactor of the session, with the secrets that only the text of the diff shows, such as
    /// the old value of a token.
    pub diff_redactor: Redactor,
    /// The commit message. It stays after a failed commit.
    pub message: TextInput,
    /// True while the message takes the typed text.
    pub editing: bool,
    /// The result of the last action, or its error.
    pub notice: Option<Message>,
}

impl GitPanel {
    fn new(message: Option<TextInput>) -> Self {
        Self {
            availability: Availability::Unknown,
            status: None,
            selected: 0,
            diff: None,
            diff_rows: 0,
            diff_top: 0,
            diff_left: 0,
            diff_redactor: secrets::redactor(&[]),
            message: message.unwrap_or_else(|| TextInput::new(false, false)),
            editing: false,
            notice: None,
        }
    }

    /// Forgets the diff of the last selection.
    fn clear_diff(&mut self) {
        self.diff = None;
        self.diff_rows = 0;
        self.diff_top = 0;
        self.diff_left = 0;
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

/// Opens the panel, or closes it when it is open. Opening reads the status. A push or a pull
/// continues after the close, and the typed message stays for the next time.
pub fn toggle(state: &mut AppState, result: &mut Update) {
    result.changed = true;
    if state.git.is_some() {
        close(state);
        return;
    }
    if state.workspace.is_none() {
        notice(state, result, "tui.notice.git_no_collection");
        return;
    }
    state.git = Some(GitPanel::new(state.git_message.take()));
    state.focus = Focus::Git;
    if !action_running(state) {
        start(state, result, GitOp::Refresh, "status");
    }
}

/// Closes the panel. The status and the diff that are read for it stop.
pub fn close(state: &mut AppState) {
    if let Some(panel) = state.git.take() {
        state.git_message = Some(panel.message);
        if state
            .git_action
            .as_ref()
            .is_some_and(|action| action.read_only)
        {
            state.git_action = None;
        }
    }
    if state.focus == Focus::Git {
        state.focus = Focus::Editor;
    }
}

/// Starts an action. Only one runs at a time (FR-085). A status or a diff that is read now gives
/// way, because its answer is old after the new action. The answer comes as `GitFinished`.
fn start(state: &mut AppState, result: &mut Update, op: GitOp, name: &'static str) -> bool {
    result.changed = true;
    if action_running(state) {
        notice(state, result, "tui.notice.refused_git");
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
    let read_only = op.read_only();
    state.git_action = Some(ActiveAction {
        name,
        cancel: cancel.clone(),
        read_only,
    });
    if !read_only && let Some(panel) = state.git.as_mut() {
        panel.notice = None;
    }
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
    panel.clear_diff();
    result.changed = true;
    load_diff(state, result);
}

/// Reads the diff of the selected file. During a push or a pull it waits, and the end of that
/// action reads it. The diff of a file with a conflict is not shown, because its files need
/// another tool (FR-083).
fn load_diff(state: &mut AppState, result: &mut Update) {
    let Some(entry) = state.git.as_ref().and_then(|panel| panel.selected_entry()) else {
        return;
    };
    if entry.group == Group::Conflicted || action_running(state) {
        return;
    }
    let untracked = entry.group == Group::Untracked;
    let path = entry.path;
    start(state, result, GitOp::Diff { path, untracked }, "diff");
}

/// Updates the redactor of the diff after a change of the diff or of the secrets of the session.
pub fn mask_diff(state: &mut AppState) {
    if let Some(panel) = state.git.as_mut()
        && let Some(diff) = &panel.diff
    {
        panel.diff_redactor = secrets::in_diff(diff, &state.registry, &state.redactor);
    }
}

/// Scrolls the diff by some rows. It stops at the first row, and when the last row is visible.
pub fn scroll_diff(state: &mut AppState, result: &mut Update, delta: isize) {
    let height = state.view.diff;
    if let Some(panel) = state.git.as_mut() {
        let last = ViewRows::last_top(panel.diff_rows, height);
        panel.diff_top = panel.diff_top.saturating_add_signed(delta).min(last);
        result.changed = true;
    }
}

/// Moves a diff that is wider than its area to the left or to the right, by half of the area.
pub fn side(state: &mut AppState, result: &mut Update, delta: isize) {
    let (height, width) = (state.view.diff, state.view.diff_width);
    let Some(panel) = state.git.as_mut() else {
        return;
    };
    let Some(diff) = &panel.diff else {
        return;
    };
    let widest = diff
        .lines()
        .skip(panel.diff_top)
        .take(height)
        .map(|row| text::row(&panel.diff_redactor, row.as_bytes(), 0..row.len()).width())
        .max()
        .unwrap_or(0);
    let last = widest.saturating_sub(width).max(panel.diff_left);
    let step = (width / 2).max(1) as isize;
    panel.diff_left = panel
        .diff_left
        .saturating_add_signed(delta * step)
        .min(last);
    result.changed = true;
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
        state.focus = Focus::Git;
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

/// Pulls the remote branch. A run or a file job refuses it (FR-101). With unsaved edits, the prompt
/// comes first, and the pull continues after the answer (FR-086).
pub fn pull(state: &mut AppState, result: &mut Update) {
    let refused = if state.run.is_some() {
        Some("tui.notice.git_refused_run")
    } else if state.busy {
        Some("tui.error.busy")
    } else if action_running(state) {
        Some("tui.notice.refused_git")
    } else {
        None
    };
    if let Some(key) = refused {
        notice(state, result, key);
        return;
    }
    if super::edits::must_wait(state, result, Action::GitPull) {
        return;
    }
    start(state, result, GitOp::Pull, "pull");
}

/// Pushes the current branch.
pub fn push(state: &mut AppState, result: &mut Update) {
    start(state, result, GitOp::Push, "push");
}

/// True while an action runs that changes the repository. A status or a diff does not count.
pub fn action_running(state: &AppState) -> bool {
    state
        .git_action
        .as_ref()
        .is_some_and(|action| !action.read_only)
}

/// True during a pull, which can change the files of the collection.
pub fn pulling(state: &AppState) -> bool {
    state
        .git_action
        .as_ref()
        .is_some_and(|action| action.name == "pull")
}

/// Stops the action of the panel. True when an action was running.
pub fn cancel(state: &mut AppState, result: &mut Update) -> bool {
    if !action_running(state) {
        return false;
    }
    if let Some(action) = &state.git_action {
        action.cancel.cancel();
    }
    notice(state, result, "tui.notice.git_cancelling");
    true
}

fn notice(state: &mut AppState, result: &mut Update, key: &'static str) {
    if let Some(panel) = state.git.as_mut() {
        panel.notice = Some(Message::new(key, Vec::new()));
    }
    state.set_status(Level::Warning, Message::new(key, Vec::new()));
    result.changed = true;
}

/// Puts the answer of an action in the panel. After each pull, also one that found a conflict, the
/// collection is read again, so the requests show what the pull changed (FR-040, FR-066).
pub fn on_finished(state: &mut AppState, result: &mut Update, outcome: GitOutcome) {
    result.changed = true;
    state.git_action = None;
    let is_diff = matches!(outcome.op, GitOp::Diff { .. });
    let read_only = outcome.op.read_only();
    let committed = outcome.committed();
    let pulled = matches!(outcome.op, GitOp::Pull);
    let name = outcome.op.name();
    // The user chose to quit after this action (FR-085), so the exit comes now.
    if !read_only && std::mem::take(&mut state.quit_after_git) {
        result.effects.push(Effect::Quit);
    }
    if committed {
        state.git_message = None;
    }
    let mut error = outcome.error;
    if let Some(panel) = state.git.as_mut() {
        match outcome.status {
            Ok(status) => {
                panel.availability = Availability::Ready;
                // The selection stays on its file, also when other files come or go.
                let before = panel.selected_entry();
                panel.status = Some(status);
                let entries = panel.entries();
                let same =
                    before.and_then(|before| entries.iter().position(|entry| *entry == before));
                panel.selected = same
                    .unwrap_or(panel.selected)
                    .min(entries.len().saturating_sub(1));
            }
            Err(message) => match message.key {
                "error.git.not_a_repository" => panel.availability = Availability::NoRepository,
                "error.git.program_not_found" => panel.availability = Availability::NoGit,
                _ if error.is_none() => error = Some(message),
                _ => {}
            },
        }
        if is_diff {
            panel.clear_diff();
            if let Some(text) = outcome.diff {
                panel.diff_rows = text.lines().count();
                panel.diff = Some(text);
            }
        }
        if committed {
            panel.message = TextInput::new(false, false);
        }
    }
    if is_diff {
        mask_diff(state);
    }
    match error {
        // The panel shows its own text when it has no repository or no program.
        Some(error) if read_only && unavailable(state) => drop(error),
        Some(error) => {
            if let Some(panel) = state.git.as_mut() {
                panel.notice = Some(error.clone());
            }
            state.set_status(Level::Error, error);
        }
        None if read_only => {}
        None => {
            let done = Message::new("tui.notice.git_done", vec![("command", name.to_owned())]);
            if let Some(panel) = state.git.as_mut() {
                panel.notice = Some(done.clone());
            }
            state.set_status(Level::Info, done);
        }
    }
    if !is_diff {
        if let Some(panel) = state.git.as_mut() {
            panel.clear_diff();
        }
        load_diff(state, result);
    }
    if pulled {
        let scan = Action::Files(Operation::Scan);
        let reloaded = super::update::update(state, scan);
        result.effects.extend(reloaded.effects);
    }
}

fn unavailable(state: &AppState) -> bool {
    state.git.as_ref().is_some_and(|panel| {
        matches!(
            panel.availability,
            Availability::NoRepository | Availability::NoGit
        )
    })
}
