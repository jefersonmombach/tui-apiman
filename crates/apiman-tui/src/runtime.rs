//! The event loop of the workspace (R3, R4). It waits for an input, a task message, a signal,
//! or the animation timer. It handles every waiting event, and then it draws at most one frame.
//! It writes nothing to the standard streams.

use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use apiman_core::i18n::I18nCatalog;
use apiman_engine::event::RunEvent;
use apiman_engine::report::Message;
use futures_core::Stream;
use ratatui::Terminal;
use ratatui::backend::Backend;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval, interval_at, timeout};

use crate::app::{
    Action, AppState, Effect, Overlay, SaveFailure, TaskEvent, TaskKind, TextEdit, token, update,
};
use crate::external_editor::{self, EditorError, ExternalEdit};
use crate::input::keys::Context;
use crate::input::{Input, Routed, convert, route};
use crate::log::Level;
use crate::memory::MemoryReader;
use crate::paths::UserDirs;
use crate::render::layout::LayoutCache;
use crate::render::theme::Theme;
use crate::tasks::engine::RedactorJob;
use crate::tasks::files;
use crate::tasks::sign_in::SignInTools;
use crate::terminal;

/// The interval of the animation timer. It runs only while `AppState.busy` is set.
pub const ANIMATION_INTERVAL: Duration = Duration::from_millis(100);

/// The interval of the timer for the remaining time of a token and for the memory use. It runs
/// always, and it causes a frame only when a visible text changes.
pub const TICK_INTERVAL: Duration = Duration::from_secs(2);

/// The longest time that an exit waits for the work that it stopped (SC-014).
pub const EXIT_WAIT: Duration = Duration::from_secs(1);

/// Why the loop ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    /// The user asked to quit.
    Quit,
    /// A signal asked the workspace to close.
    Signal,
    /// The input stream ended, so the terminal is gone.
    InputClosed,
    /// A panic happened. The panic hook has written its message.
    Panicked,
}

/// The result of a loop: why it ended, and how many frames it drew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    pub exit: Exit,
    pub frames: usize,
}

/// Everything the loop needs besides the terminal and the input.
pub struct LoopContext<'a> {
    pub state: &'a mut AppState,
    pub catalog: &'a I18nCatalog,
    pub theme: &'a Theme,
    pub cache: &'a mut LayoutCache,
    /// The directories where the preferences are saved.
    pub dirs: &'a UserDirs,
    /// Where the file jobs send their results.
    pub jobs: &'a UnboundedSender<Action>,
    /// Where the copied texts go.
    pub clipboard: &'a mut dyn crate::clipboard::Writer,
    /// What a sign-in needs: the browser and the pages for it.
    pub sign_in: &'a SignInTools,
    /// Reads the memory use of the process.
    pub memory: &'a mut dyn MemoryReader,
}

/// The inputs of the loop. The external editor reads the same terminal, so the loop pauses its
/// own reader during an edit (R12).
pub trait InputSource: Stream<Item = Input> + Unpin {
    /// Stops the reader, so another program gets the keys.
    fn pause(&mut self) {}
    /// Starts a new reader.
    fn resume(&mut self) {}
}

/// The work of the loop that must end before the exit.
#[derive(Default)]
struct Running {
    /// The thread of the last run.
    run: Option<JoinHandle<()>>,
    /// The thread of the last token action.
    token: Option<JoinHandle<()>>,
    editor: Option<Editing>,
}

/// An edit in the external editor.
struct Editing {
    /// The field that gets the text.
    path: String,
    stop: Arc<AtomicBool>,
    job: JoinHandle<Result<String, EditorError>>,
}

/// One event of a turn.
enum Event {
    Input(Input),
    Action(Action),
}

/// Maps an input to an action. A mouse event uses the regions of the last frame, and the other
/// events use the key table.
fn input_action(input: &Input, state: &AppState, cache: &LayoutCache) -> Option<Action> {
    match input {
        Input::Mouse(event) => crate::input::mouse::action(*event, state, cache),
        other => action_for(other, state),
    }
}

/// Maps an input to an action. The contexts are the open panel or dialog, then the global keys.
pub fn action_for(input: &Input, state: &AppState) -> Option<Action> {
    if let Input::Resize = input {
        return Some(Action::Resize);
    }
    // In a text with more than one line, Up, Down, and Tab belong to the text too.
    let long_text = state.git.as_ref().is_some_and(|panel| panel.editing)
        || state
            .workspace
            .as_ref()
            .and_then(|workspace| workspace.open.as_ref()?.input.as_ref())
            .is_some_and(|input| !input.single_line());
    // A text is open in the find box or in an edit of a value, so its keys come first.
    let typing = state.workspace.as_ref().is_some_and(|workspace| {
        workspace.tree.find.is_some()
            || workspace
                .open
                .as_ref()
                .is_some_and(|open| open.input.is_some())
    }) || state
        .response
        .as_ref()
        .is_some_and(|view| view.search_input.is_some())
        || state.git.as_ref().is_some_and(|panel| panel.editing);
    let focus = Context::Panel(state.focus);
    let contexts: &[Context] = match state.overlay {
        Some(Overlay::Preferences) => &[Context::Form, Context::Global],
        Some(Overlay::Help | Overlay::LogViewer) => &[Context::Help, Context::Global],
        // The prompt for a folder is a text field, so its keys edit the text.
        Some(Overlay::PathInput) => &[Context::TextField, Context::Global],
        // The name prompt has a text and the choice of the protocol. The letters go to the text.
        Some(Overlay::NameInput) => &[Context::TextField, Context::Name, Context::Global],
        Some(Overlay::SignIn) => &[Context::SignIn, Context::TextField, Context::Global],
        Some(_) => &[Context::Dialog, Context::Global],
        None if long_text => &[Context::LongText, Context::TextField, Context::Global],
        None if typing => &[Context::TextField, Context::Global],
        None => &[focus, Context::Outside, Context::Global],
    };
    match route(input, contexts) {
        Routed::Command(command) => Some(command.action()),
        Routed::Text(text) => Some(Action::Text(TextEdit::Paste(text.to_owned()))),
        Routed::Character(character) => Some(Action::Text(TextEdit::Insert(character))),
        Routed::Mouse(_) | Routed::Ignored => None,
    }
}

/// Runs the loop until one of the exits of `Exit`. `inputs` yields the terminal events, and
/// `tasks` yields the messages of the background tasks. `shutdown` completes when a signal
/// arrives. Each exit stops the work first, and it waits for the end of that work for a short time.
pub async fn run_loop<B, S>(
    terminal: &mut Terminal<B>,
    context: LoopContext<'_>,
    inputs: S,
    tasks: &mut UnboundedReceiver<Action>,
    shutdown: impl Future<Output = ()>,
) -> io::Result<Summary>
where
    B: Backend,
    B::Error: std::fmt::Display,
    S: InputSource,
{
    let mut running = Running::default();
    let LoopContext {
        state,
        catalog,
        theme,
        cache,
        dirs,
        jobs,
        clipboard,
        sign_in,
        memory,
    } = context;
    let context = LoopContext {
        state: &mut *state,
        catalog,
        theme,
        cache,
        dirs,
        jobs,
        clipboard,
        sign_in,
        memory,
    };
    let summary = turns(terminal, context, inputs, tasks, shutdown, &mut running).await;
    stop_work(state, running).await;
    summary
}

/// Stops the run, the token action, the Git action, the search, and the editor. The responses and
/// the text of an edit have temporary files, and the end of their work deletes them (SC-014). The
/// end of a run or of a token action also closes the port of its sign-in.
async fn stop_work(state: &AppState, running: Running) {
    if let Some(run) = &state.run {
        run.cancel.cancel();
    }
    if let Some(active) = &state.token.active {
        active.cancel.cancel();
    }
    if let Some(action) = &state.git_action {
        action.cancel.cancel();
    }
    if let Some(search) = state
        .response
        .as_ref()
        .and_then(|view| view.search.as_ref())
    {
        search.cancel.store(true, Ordering::Relaxed);
    }
    if let Some(editing) = &running.editor {
        editing.stop.store(true, Ordering::Relaxed);
    }
    let _ = timeout(EXIT_WAIT, async {
        if let Some(job) = running.run {
            let _ = job.await;
        }
        if let Some(job) = running.token {
            let _ = job.await;
        }
        if let Some(editing) = running.editor {
            let _ = editing.job.await;
        }
    })
    .await;
}

/// The turns of the loop. Each turn waits for one event, handles all waiting events, and draws at
/// most one frame.
async fn turns<B, S>(
    terminal: &mut Terminal<B>,
    context: LoopContext<'_>,
    mut inputs: S,
    tasks: &mut UnboundedReceiver<Action>,
    shutdown: impl Future<Output = ()>,
    running: &mut Running,
) -> io::Result<Summary>
where
    B: Backend,
    B::Error: std::fmt::Display,
    S: InputSource,
{
    let LoopContext {
        state,
        catalog,
        theme,
        cache,
        dirs,
        jobs,
        clipboard,
        sign_in,
        memory,
    } = context;
    let mut frames = 0;
    let mut animation: Option<Interval> = None;
    let mut slow = interval_at(Instant::now() + TICK_INTERVAL, TICK_INTERVAL);
    // A late tick does not cause more ticks.
    slow.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // A change during an external edit is drawn after the edit.
    let mut changed = false;
    tokio::pin!(shutdown);
    // The mouse capture was started with the preference, and it follows the preference after.
    let mut mouse_on = state.preferences.mouse;

    state.memory.set(memory.resident_bytes(), catalog);
    draw(terminal, state, catalog, theme, cache, &mut frames)?;
    loop {
        let end = |exit| Ok(Summary { exit, frames });
        if terminal::panicked() {
            return end(Exit::Panicked);
        }
        refresh_redactor(state, jobs);
        refresh_authorization(state, jobs);
        if state.working() && running.editor.is_none() {
            if animation.is_none() {
                animation = Some(interval(ANIMATION_INTERVAL));
            }
        } else {
            animation = None;
        }

        let mut input_closed = false;
        let mut queue: VecDeque<Event> = VecDeque::new();
        tokio::select! {
            biased;
            () = &mut shutdown => return end(Exit::Signal),
            next = next_item(&mut inputs), if running.editor.is_none() => match next {
                Some(input) => queue.push_back(Event::Input(input)),
                None => input_closed = true,
            },
            Some(action) = tasks.recv() => queue.push_back(Event::Action(action)),
            outcome = edited(&mut running.editor) => {
                let path = running.editor.take().map(|editing| editing.path);
                inputs.resume();
                if let Err(error) = terminal::resume_workspace() {
                    terminal_failed(state, &error);
                }
                // The editor wrote on the screen, so each cell is drawn again. `clear` would ask
                // the terminal for the cursor position, and it does nothing without an answer.
                if let Ok(size) = terminal.size() {
                    let _ = terminal.resize(size.into());
                }
                changed = true;
                if let Some(path) = path {
                    queue.push_back(Event::Action(Action::ExternalEdited { path, outcome }));
                }
            }
            () = tick(&mut animation) => changed = true,
            _ = slow.tick() => {
                changed |= state.memory.set(memory.resident_bytes(), catalog);
                queue.push_back(Event::Action(Action::Tick));
            }
        }

        // Handle every event that is already waiting, without waiting for more.
        while running.editor.is_none() && !input_closed {
            match timeout(Duration::ZERO, next_item(&mut inputs)).await {
                Ok(Some(input)) => queue.push_back(Event::Input(input)),
                Ok(None) => input_closed = true,
                Err(_) => break,
            }
        }
        while let Ok(action) = tasks.try_recv() {
            queue.push_back(Event::Action(action));
        }

        while let Some(event) = queue.pop_front() {
            // The meaning of a key depends on the state, so each input is mapped after the events
            // before it. The keys that follow an Enter can thus belong to the text it opened.
            let action = match event {
                Event::Action(action) => action,
                Event::Input(input) => match input_action(&input, state, cache) {
                    Some(action) => action,
                    None => continue,
                },
            };
            log_action(state, &action);
            let result = update(state, action);
            changed |= result.changed;
            for effect in result.effects {
                match effect {
                    // An exit now would lose the text in the editor.
                    Effect::Quit if running.editor.is_some() => {}
                    Effect::Quit => return end(Exit::Quit),
                    Effect::Run(start) => {
                        running.run = crate::tasks::engine::start(jobs, start, sign_in);
                    }
                    Effect::Token(slot) => {
                        running.token = crate::tasks::engine::start_token(jobs, slot, sign_in);
                    }
                    Effect::External(edit) => match start_editor(edit, dirs) {
                        Ok(editing) => {
                            // The terminal goes to the editor, with the keys and the signals.
                            inputs.pause();
                            running.editor = Some(editing);
                        }
                        Err((path, error)) => {
                            let outcome = Err(error);
                            let action = Action::ExternalEdited { path, outcome };
                            queue.push_back(Event::Action(action));
                        }
                    },
                    Effect::Clipboard(copy) => {
                        if let Err(detail) = clipboard.write(&copy) {
                            // The text is never logged, only the reason of the failure.
                            let key = "tui.error.clipboard";
                            state.logger.record(
                                "clipboard_failed",
                                &[("error", key.to_owned()), ("detail", detail)],
                                &state.redactor,
                            );
                            state.set_status(Level::Error, Message::new(key, Vec::new()));
                        }
                    }
                    Effect::ReadCopy(slot) => crate::tasks::viewer::spawn_copy(jobs, slot),
                    Effect::Load(slot) => crate::tasks::viewer::spawn_load(jobs, slot),
                    Effect::Search(slot) => crate::tasks::viewer::spawn_search(jobs, slot),
                    Effect::Git(slot) => crate::tasks::git::spawn(jobs, slot),
                    Effect::Files(job) => files::spawn(jobs, job),
                    Effect::Open(job) => files::spawn_open(jobs, job),
                    Effect::Save(request) => {
                        // The copy of the document is in memory, so it is cheap to take here.
                        if let Some(item) = token::item(state) {
                            let crate::app::token::ItemCopy {
                                collection,
                                path,
                                document,
                            } = item;
                            files::spawn_save(jobs, collection, path, document, request);
                        }
                    }
                    Effect::SavePreferences(preferences) => {
                        // The file is small, so the save runs here. Its answer is an action.
                        let failure = preferences.save(dirs).err().map(|error| {
                            Message::new(
                                "tui.error.preferences_save",
                                vec![("error", error.to_string())],
                            )
                        });
                        queue.push_back(Event::Action(Action::PreferencesSaved(failure)));
                    }
                }
            }
        }
        if state.preferences.mouse != mouse_on {
            mouse_on = state.preferences.mouse;
            if let Err(error) = crate::terminal::set_mouse_capture(mouse_on) {
                terminal_failed(state, &error);
            }
        }
        if changed && running.editor.is_none() {
            draw(terminal, state, catalog, theme, cache, &mut frames)?;
            changed = false;
        }
        if input_closed {
            return Ok(Summary {
                exit: Exit::InputClosed,
                frames,
            });
        }
    }
}

/// Gives the terminal back and starts the editor on the blocking pool. Without a command, the
/// screen does not change.
fn start_editor(edit: ExternalEdit, dirs: &UserDirs) -> Result<Editing, (String, EditorError)> {
    let ExternalEdit { path, text, suffix } = edit;
    let visual = std::env::var("VISUAL").ok();
    let editor = std::env::var("EDITOR").ok();
    let command = match external_editor::command(visual.as_deref(), editor.as_deref()) {
        Ok(command) => command,
        Err(error) => return Err((path, error)),
    };
    terminal::suspend_workspace();
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let tmp = dirs.tmp();
    let job = tokio::task::spawn_blocking(move || {
        external_editor::edit(&text, suffix, &command, &tmp, &flag)
    });
    Ok(Editing { path, stop, job })
}

/// Waits for the end of the edit. Without an edit it never completes.
async fn edited(editor: &mut Option<Editing>) -> Result<String, EditorError> {
    match editor {
        Some(editing) => match (&mut editing.job).await {
            Ok(outcome) => outcome,
            Err(error) => Err(EditorError::Io(error.to_string())),
        },
        None => std::future::pending().await,
    }
}

fn terminal_failed(state: &mut AppState, error: &io::Error) {
    state.logger.record(
        "terminal_failed",
        &[
            ("error", "tui.error.terminal".to_owned()),
            ("detail", error.to_string()),
        ],
        &state.redactor,
    );
}

/// Starts a job for a new redactor when the secrets can have changed. During a run, the session is
/// on the engine thread, so the job waits for the end of the run.
fn refresh_redactor(state: &mut AppState, jobs: &UnboundedSender<Action>) {
    if !state.redactor_stale || state.run.is_some() || state.workspace.is_none() {
        return;
    }
    state.redactor_stale = false;
    let generation = state.begin_task(TaskKind::Redactor);
    if let Some(job) = redactor_job(state, generation) {
        crate::tasks::engine::spawn_redactor(jobs, job);
    }
}

/// The values of the session for a job.
fn redactor_job(state: &AppState, generation: u64) -> Option<RedactorJob> {
    let workspace = state.workspace.as_ref()?;
    Some(RedactorJob {
        generation,
        registry: Arc::clone(&state.registry),
        collection: Arc::clone(&workspace.collection),
        options: state.run_options(),
        session: state.session.clone(),
        open: token::item(state),
    })
}

/// Starts a job for the effective authorization when it can have changed. An item without an
/// authorization tab needs none.
fn refresh_authorization(state: &mut AppState, jobs: &UnboundedSender<Action>) {
    if !std::mem::take(&mut state.token.stale) {
        return;
    }
    let open = state.workspace.as_ref().and_then(|w| w.open.as_ref());
    let tabs = open.and_then(|open| open.document.tabs(&state.registry));
    if !tabs.is_some_and(|tabs| tabs.iter().any(|tab| tab.authorization)) {
        return;
    }
    let generation = state.begin_task(TaskKind::Authorization);
    if let Some(job) = redactor_job(state, generation) {
        state.token.pending = true;
        crate::tasks::engine::spawn_authorization(jobs, generation, job);
    }
}

/// Records an event of the log for an action, such as an accepted message of a background task
/// (R3, FR-046). `update` does no I/O, so the log is written here. A failed write gives a status
/// message.
fn log_action(state: &mut AppState, action: &Action) {
    let entry = match action {
        Action::ExternalEdited {
            outcome: Err(error),
            ..
        } => Some(("editor_failed", vec![("error", error.key().to_owned())])),
        Action::Task {
            kind,
            generation,
            event,
        } if state.accepts(*kind, *generation) => task_entry(event),
        _ => None,
    };
    if let Some((event, values)) = entry
        && let Some(message) = state.logger.record(event, &values, &state.redactor)
    {
        state.set_status(Level::Error, message);
    }
}

type Entry = (&'static str, Vec<(&'static str, String)>);

/// The log entry of a task message. The value `error` is a translation key, so the log contains no
/// text of a server or of a program (user-files.md).
fn task_entry(event: &TaskEvent) -> Option<Entry> {
    match event {
        TaskEvent::Scanned {
            collection,
            duration_ms,
        } => Some((
            "collection_scanned",
            vec![
                ("items", files::item_count(collection.items()).to_string()),
                ("duration_ms", duration_ms.to_string()),
            ],
        )),
        TaskEvent::Failed { operation, message } => Some(file_failed(operation, message)),
        TaskEvent::SaveFailed(SaveFailure::Other(message)) => Some(file_failed("save", message)),
        TaskEvent::GitFinished(outcome) => match &outcome.error {
            Some(message) => Some((
                "git_failed",
                vec![
                    ("action", outcome.op.name().to_owned()),
                    ("error", message.key.to_owned()),
                ],
            )),
            // The panel reads the status and the diff itself, so they are not events of the user.
            None if outcome.op.read_only() => None,
            None => Some((
                "git_finished",
                vec![
                    ("action", outcome.op.name().to_owned()),
                    ("duration_ms", outcome.duration_ms.to_string()),
                ],
            )),
        },
        TaskEvent::RunEvent(RunEvent::StepFinished { result, .. }) => {
            crate::app::runs::step_log_entry(result)
        }
        TaskEvent::RunFinished(done) => done.log_entry(),
        TaskEvent::TokenFinished(done) => Some(token::log_entry(done)),
        _ => None,
    }
}

/// The log entry of an operation that failed, with the file when the message names one.
pub fn file_failed(operation: &str, message: &Message) -> Entry {
    let mut values = vec![("operation", operation.to_owned())];
    if let Some((_, path)) = message.args.iter().find(|(name, _)| *name == "path") {
        values.push(("path", path.clone()));
    }
    values.push(("error", message.key.to_owned()));
    ("file_failed", values)
}

/// Draws one frame, unless a panic happened.
fn draw<B>(
    terminal: &mut Terminal<B>,
    state: &mut AppState,
    catalog: &I18nCatalog,
    theme: &Theme,
    cache: &mut LayoutCache,
    frames: &mut usize,
) -> io::Result<()>
where
    B: Backend,
    B::Error: std::fmt::Display,
{
    if terminal::panicked() {
        return Ok(());
    }
    terminal
        .draw(|frame| crate::render::draw(frame, state, catalog, theme, cache))
        .map_err(|error| io::Error::other(error.to_string()))?;
    state.view = cache.view;
    *frames += 1;
    Ok(())
}

/// The next item of a stream. It is a future of the `futures-core` trait only.
async fn next_item<S>(stream: &mut S) -> Option<S::Item>
where
    S: Stream + Unpin,
{
    std::future::poll_fn(|cx| Pin::new(&mut *stream).poll_next(cx)).await
}

/// Waits for the next animation tick. Without a timer it never completes.
async fn tick(animation: &mut Option<Interval>) {
    match animation {
        Some(timer) => {
            timer.tick().await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Converts the terminal events of crossterm into inputs. A stream of terminal events uses it.
pub fn to_input(event: crossterm::event::Event) -> Option<Input> {
    convert(event)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::task::Poll;

    use crossterm::event::{KeyCode, KeyModifiers};
    use ratatui::backend::TestBackend;
    use tokio::sync::mpsc;

    use super::*;
    use crate::preferences::Preferences;

    /// A stream of inputs that is ready at once and then ends.
    struct Scripted(VecDeque<Input>);

    impl Stream for Scripted {
        type Item = Input;
        fn poll_next(
            mut self: Pin<&mut Self>,
            _: &mut std::task::Context<'_>,
        ) -> Poll<Option<Input>> {
            Poll::Ready(self.0.pop_front())
        }
    }

    impl InputSource for Scripted {}

    /// A clipboard that takes nothing.
    struct NoClipboard;

    impl crate::clipboard::Writer for NoClipboard {
        fn write(&mut self, _: &crate::clipboard::Copy) -> Result<(), String> {
            Ok(())
        }
    }

    struct NoMemory;

    impl MemoryReader for NoMemory {
        fn resident_bytes(&mut self) -> Option<u64> {
            None
        }
    }

    struct NoBrowser;

    impl crate::browser::Browser for NoBrowser {
        fn open(&self, _: &str) {}
    }

    fn run(inputs: Vec<Input>, tasks: Vec<Action>) -> (Summary, AppState, Terminal<TestBackend>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let catalog = I18nCatalog::english();
        let theme = Theme::new(true, true);
        let mut state = AppState::new(Preferences::default());
        let mut cache = LayoutCache::default();
        let dirs = UserDirs::default();
        let tools = SignInTools {
            browser: Arc::new(NoBrowser),
            pages: Arc::new(crate::tasks::sign_in::Pages::new(&catalog)),
        };
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let (sender, mut receiver) = mpsc::unbounded_channel();
        for task in tasks {
            sender.send(task).unwrap();
        }
        let summary = runtime
            .block_on(run_loop(
                &mut terminal,
                LoopContext {
                    state: &mut state,
                    catalog: &catalog,
                    theme: &theme,
                    cache: &mut cache,
                    dirs: &dirs,
                    jobs: &sender,
                    clipboard: &mut NoClipboard,
                    sign_in: &tools,
                    memory: &mut NoMemory,
                },
                Scripted(inputs.into()),
                &mut receiver,
                std::future::pending(),
            ))
            .unwrap();
        (summary, state, terminal)
    }

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Input {
        Input::Key(code, modifiers)
    }

    #[test]
    fn quit_ends_the_loop_with_quit() {
        let (summary, _, _) = run(
            vec![key(KeyCode::Char('q'), KeyModifiers::CONTROL)],
            Vec::new(),
        );
        assert_eq!(summary.exit, Exit::Quit);
    }

    #[test]
    fn an_input_that_changes_nothing_draws_no_frame() {
        let (summary, _, _) = run(
            vec![key(KeyCode::Char('x'), KeyModifiers::NONE)],
            Vec::new(),
        );
        // The first frame is always drawn. The unbound key adds none.
        assert_eq!(summary.frames, 1);
        assert_eq!(summary.exit, Exit::InputClosed);
    }

    #[test]
    fn waiting_events_are_handled_before_one_frame() {
        let (summary, state, _) = run(
            vec![
                key(KeyCode::Tab, KeyModifiers::NONE),
                key(KeyCode::Tab, KeyModifiers::NONE),
                key(KeyCode::Tab, KeyModifiers::NONE),
            ],
            Vec::new(),
        );
        assert_eq!(state.focus, crate::app::Focus::Tree);
        // One frame at the start and one frame for all three changes.
        assert_eq!(summary.frames, 2);
    }

    #[test]
    fn a_task_message_is_applied() {
        let (summary, state, _) = run(Vec::new(), vec![Action::Resize]);
        assert!(summary.frames >= 1);
        assert_eq!(state.focus, crate::app::Focus::Tree);
    }

    #[test]
    fn a_paste_outside_a_text_field_changes_nothing() {
        let (summary, _, _) = run(vec![Input::Paste("text".into())], Vec::new());
        assert_eq!(summary.frames, 1);
    }

    #[test]
    fn resize_draws_one_frame() {
        let (summary, _, _) = run(vec![Input::Resize], Vec::new());
        assert_eq!(summary.frames, 2);
    }

    #[test]
    fn the_action_of_a_key_depends_on_the_open_dialog() {
        let mut state = AppState::new(Preferences::default());
        let esc = Input::Key(KeyCode::Esc, KeyModifiers::NONE);
        assert!(matches!(
            action_for(&esc, &state),
            Some(Action::CloseOverlay)
        ));
        state.overlay = Some(crate::app::Overlay::Help);
        assert!(matches!(
            action_for(&esc, &state),
            Some(Action::CloseOverlay)
        ));
    }
}
