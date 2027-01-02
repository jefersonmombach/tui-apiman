//! Send (F5), run (F6), and cancel (Ctrl+C) (R3, R7, FR-020, FR-069 to FR-073, FR-101).
//!
//! `update` starts a run and reads its messages. It does no I/O: the run goes to the engine thread
//! through an effect, and the thread sends its messages back as actions.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use apiman_core::collection::{Collection, IndexItem, ItemId, ItemKind, RequestDocument};
use apiman_engine::cancel::CancelToken;
use apiman_engine::event::RunEvent;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::{Message, RunStatus, StepResult, StepStatus};
use apiman_engine::session::RunSession;

use super::state::{AppState, TaskKind, Work};
use super::update::Update;
use crate::log::Level;
use crate::tasks::engine::RunOutcome;

/// The kinds of run. Send runs the open request with its unsaved edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Send,
    Folder,
    Collection,
}

/// The run in progress. It exists only while the engine thread runs.
#[derive(Debug)]
pub struct RunState {
    pub kind: RunKind,
    pub completed: usize,
    pub total: usize,
    pub cancel: CancelToken,
    pub started: Instant,
    /// The name and the status of each step that ended. The panel lists them during the run.
    pub steps: Vec<(String, StepStatus)>,
}

impl Drop for RunState {
    /// The engine thread must not outlive the state, for example after a panic. A cancel after the
    /// end of the run has no effect.
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// What the engine thread needs for one run.
pub struct RunRequest {
    pub generation: u64,
    pub registry: Arc<ExecutorRegistry>,
    pub collection: Arc<Collection>,
    pub target: RunTarget,
    /// The open document, for Send. It replaces the file of a request target (FR-069).
    pub draft: Option<RequestDocument>,
    pub options: RunOptions,
    pub session: RunSession,
    pub cancel: CancelToken,
    pub total_limit: Option<u64>,
}

/// A run for the runtime. The runtime takes the request out once. The slot makes the effect
/// comparable and cloneable, which the effect type needs.
#[derive(Clone)]
pub struct RunStart(Arc<Mutex<Option<Box<RunRequest>>>>);

impl RunStart {
    pub fn new(request: RunRequest) -> Self {
        Self(Arc::new(Mutex::new(Some(Box::new(request)))))
    }

    /// The request, the first time only.
    pub fn take(&self) -> Option<Box<RunRequest>> {
        self.0.lock().ok()?.take()
    }
}

impl std::fmt::Debug for RunStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RunStart")
    }
}

impl PartialEq for RunStart {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for RunStart {}

/// The end of a run. The outcome has the store, which is not cloneable, so the task event shares
/// it through a slot that the update takes out once.
#[derive(Clone)]
pub struct RunDone(Arc<Mutex<Option<RunOutcome>>>);

impl RunDone {
    pub fn new(outcome: RunOutcome) -> Self {
        Self(Arc::new(Mutex::new(Some(outcome))))
    }

    pub fn take(&self) -> Option<RunOutcome> {
        self.0.lock().ok()?.take()
    }
}

impl RunDone {
    /// The log entry of the end of the run. The outcome stays in the slot.
    pub fn log_entry(&self) -> Option<(&'static str, Vec<(&'static str, String)>)> {
        let guard = self.0.lock().ok()?;
        let outcome = guard.as_ref()?;
        Some(match &outcome.report {
            Ok(report) => (
                "run_finished",
                vec![
                    ("status", format!("{:?}", report.status).to_lowercase()),
                    ("steps", report.steps.len().to_string()),
                    ("duration_ms", report.duration_ms.to_string()),
                ],
            ),
            Err(error) => (
                "file_failed",
                vec![
                    ("operation", "run".to_owned()),
                    ("error", error.key().to_owned()),
                ],
            ),
        })
    }
}

impl std::fmt::Debug for RunDone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RunDone")
    }
}

/// The log entry of a step that did not pass: its file and the key of its error (R14).
pub fn step_log_entry(step: &StepResult) -> Option<(&'static str, Vec<(&'static str, String)>)> {
    if !matches!(step.status, StepStatus::Failed | StepStatus::Error) {
        return None;
    }
    let error = step
        .error
        .as_ref()
        .or_else(|| step.assertions.iter().find_map(|a| a.error.as_ref()))
        .or_else(|| step.captures.iter().find_map(|c| c.error.as_ref()))
        .map_or("tui.response.step_failed", |message| message.key);
    Some((
        "step_failed",
        vec![("request", step.path.clone()), ("error", error.to_owned())],
    ))
}

/// Starts a Send of the open request. An edit in progress is written first, so the request has the
/// values that the user sees.
pub fn send(state: &mut AppState, result: &mut Update) {
    if !super::edits::commit_running_edit(state, result) {
        return;
    }
    let open = state
        .workspace
        .as_ref()
        .and_then(|workspace| workspace.open.as_ref())
        .and_then(|open| Some((open.path.clone(), open.document.request()?.clone())));
    // The settings of a folder are no request.
    let Some((path, document)) = open else {
        result.changed = true;
        state.set_status(
            Level::Warning,
            Message::new("tui.notice.send_no_request", Vec::new()),
        );
        return;
    };
    let Some(id) = state
        .workspace
        .as_ref()
        .and_then(|w| id_of(w.collection.items(), &path))
    else {
        return;
    };
    start(
        state,
        result,
        RunKind::Send,
        RunTarget::Request(id),
        Some(document),
    );
}

/// Starts a run of the selected folder. Without a selected folder, and for the root, it runs the
/// collection (F6).
pub fn run(state: &mut AppState, result: &mut Update) {
    let selected = state
        .workspace
        .as_ref()
        .and_then(|w| w.tree.selected_row())
        .filter(|row| !row.is_root())
        .map(|row| (row.path.clone(), row.kind));
    let collection_has_open_edits = state
        .workspace
        .as_ref()
        .and_then(|w| w.open.as_ref())
        .is_some_and(|open| open.document.is_modified());
    let folder = selected.filter(|(_, kind)| *kind == ItemKind::Folder);
    let (kind, target) = match folder {
        None => (RunKind::Collection, RunTarget::Collection),
        Some((path, _)) => {
            let Some(id) = state
                .workspace
                .as_ref()
                .and_then(|w| id_of(w.collection.items(), &path))
            else {
                return;
            };
            (RunKind::Folder, RunTarget::Folder(id))
        }
    };
    let started = start(state, result, kind, target, None);
    // A folder run or a collection run uses the saved files, so the user must know about the edits
    // of the open request (FR-071).
    if started && collection_has_open_edits {
        state.set_status(
            Level::Warning,
            Message::new("tui.notice.run_saved_only", Vec::new()),
        );
    }
}

/// Cancels the run in progress. The completed steps keep their results (FR-020).
pub fn cancel(state: &mut AppState, result: &mut Update) {
    if let Some(run) = &state.run {
        run.cancel.cancel();
        result.changed = true;
        state.set_status(
            Level::Info,
            Message::new("tui.notice.run_cancelling", Vec::new()),
        );
    }
}

/// Cancels the run without a message. The exit path uses it (SC-014).
pub fn cancel_for_exit(state: &AppState) {
    if let Some(run) = &state.run {
        run.cancel.cancel();
    }
}

/// Starts a run unless another one is active or a file job runs. It returns `true` when the run
/// starts.
fn start(
    state: &mut AppState,
    result: &mut Update,
    kind: RunKind,
    target: RunTarget,
    draft: Option<RequestDocument>,
) -> bool {
    result.changed = true;
    if state.run.is_some() {
        // A second run command does not stop the active run (FR-073).
        state.set_status(
            Level::Warning,
            Message::new("tui.notice.run_active", Vec::new()),
        );
        return false;
    }
    if let Some(refusal) = state.refusal(Work::Run) {
        state.set_status(Level::Warning, refusal);
        return false;
    }
    let Some(workspace) = state.workspace.as_ref() else {
        return false;
    };
    let collection = Arc::clone(&workspace.collection);
    let options = state.run_options();
    let total_limit = if kind == RunKind::Send {
        None
    } else {
        Some(state.preferences.run_size_limit)
    };
    let generation = state.begin_task(TaskKind::Run);
    let cancel = CancelToken::new();
    state.run = Some(RunState {
        kind,
        completed: 0,
        total: 0,
        cancel: cancel.clone(),
        started: Instant::now(),
        steps: Vec::new(),
    });
    // The results of the last run are deleted when a new run starts (FR-077).
    state.results = None;
    state.response = None;
    // The copy has the same tokens, so the user can show and clear them during the run.
    let session = state.session.clone();
    result
        .effects
        .push(super::action::Effect::Run(RunStart::new(RunRequest {
            generation,
            registry: Arc::clone(&state.registry),
            collection,
            target,
            draft,
            options,
            session,
            cancel,
            total_limit,
        })));
    true
}

/// A message of the engine thread: the total steps, or one step that ended.
pub fn on_event(state: &mut AppState, event: RunEvent) {
    let Some(run) = state.run.as_mut() else {
        return;
    };
    match event {
        RunEvent::RunStarted { total_steps } => run.total = total_steps,
        RunEvent::StepFinished { result, .. } => {
            run.completed += 1;
            run.steps.push((result.name, result.status));
        }
        _ => return,
    }
    let text = [
        ("completed", run.completed.to_string()),
        ("total", run.total.to_string()),
    ];
    state.set_status(
        Level::Info,
        Message::new("tui.notice.run_progress", text.to_vec()),
    );
}

/// The end of the engine thread. The session and the store come back, and the status tells the
/// outcome.
pub fn on_finished(state: &mut AppState, done: RunDone) {
    state.run = None;
    // The run can have captured new secrets.
    state.redactor_stale = true;
    state.token.stale = true;
    let Some(outcome) = done.take() else {
        // The session of the run is lost, and its tokens with it.
        state.session.clear();
        state.set_status(Level::Error, Message::new("error.run.panicked", Vec::new()));
        return;
    };
    state.session = outcome.session;
    state.results = Some(outcome.store);
    match outcome.report {
        Ok(report) => {
            let (level, key) = match report.status {
                RunStatus::Passed => (Level::Info, "tui.notice.run_passed"),
                RunStatus::Failed => (Level::Warning, "tui.notice.run_failed"),
                RunStatus::Cancelled => (Level::Warning, "tui.notice.run_cancelled"),
            };
            state.set_status(level, Message::new(key, Vec::new()));
        }
        Err(error) => {
            state.set_status(Level::Error, Message::new(error.key(), error.args()));
        }
    }
}

/// The ID of the item at a path, found in the index.
pub(crate) fn id_of(items: &[IndexItem], path: &std::path::Path) -> Option<ItemId> {
    items.iter().find_map(|item| {
        if item.path.as_path() == path {
            Some(item.id)
        } else {
            id_of(&item.children, path)
        }
    })
}
