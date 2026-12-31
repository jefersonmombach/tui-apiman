//! The event loop of the workspace (R3, R4). It waits for an input, a task message, a signal,
//! or the animation timer. It handles every waiting event, and then it draws at most one frame.
//! It writes nothing to the standard streams.

use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::time::Duration;

use apiman_core::i18n::I18nCatalog;
use apiman_engine::report::Message;
use futures_core::Stream;
use ratatui::Terminal;
use ratatui::backend::Backend;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::time::{Interval, interval, timeout};

use crate::app::{Action, AppState, Effect, Overlay, SaveFailure, TaskEvent, TextEdit, update};
use crate::external_editor;
use crate::input::keys::Context;
use crate::input::{Input, Routed, convert, route};
use crate::log::Level;
use crate::paths::UserDirs;
use crate::render::layout::LayoutCache;
use crate::render::theme::Theme;
use crate::tasks::files;
use crate::terminal;

/// The interval of the animation timer. It runs only while `AppState.busy` is set.
pub const ANIMATION_INTERVAL: Duration = Duration::from_millis(100);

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
        Some(Overlay::Help) => &[Context::Help, Context::Global],
        // The prompt for a folder is a text field, so its keys edit the text.
        Some(Overlay::PathInput) => &[Context::TextField, Context::Global],
        // The name prompt edits its text first, then the protocol choice of the dialog.
        Some(Overlay::NameInput) => &[Context::TextField, Context::Dialog, Context::Global],
        Some(_) => &[Context::Dialog, Context::Global],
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
/// arrives.
pub async fn run_loop<B, S>(
    terminal: &mut Terminal<B>,
    context: LoopContext<'_>,
    mut inputs: S,
    tasks: &mut UnboundedReceiver<Action>,
    shutdown: impl Future<Output = ()>,
) -> io::Result<Summary>
where
    B: Backend,
    B::Error: std::fmt::Display,
    S: Stream<Item = Input> + Unpin,
{
    let LoopContext {
        state,
        catalog,
        theme,
        cache,
        dirs,
        jobs,
    } = context;
    let mut frames = 0;
    let mut animation: Option<Interval> = None;
    // The thread of the run in progress. The exit waits for it.
    let mut run_waiter: Option<tokio::task::JoinHandle<()>> = None;
    tokio::pin!(shutdown);
    // The mouse capture was started with the preference, and it follows the preference after.
    let mut mouse_on = state.preferences.mouse;
    // The native clipboard lives until the exit, because it supplies the text on some systems.
    let mut native = crate::clipboard::Native::default();

    draw(terminal, state, catalog, theme, cache, &mut frames)?;
    loop {
        if terminal::panicked() {
            return Ok(Summary {
                exit: Exit::Panicked,
                frames,
            });
        }
        if state.busy {
            if animation.is_none() {
                animation = Some(interval(ANIMATION_INTERVAL));
            }
        } else {
            animation = None;
        }

        let mut changed = false;
        let mut input_closed = false;
        let mut pending: Vec<Action> = Vec::new();
        tokio::select! {
            biased;
            () = &mut shutdown => {
                return Ok(Summary { exit: Exit::Signal, frames });
            }
            next = next_item(&mut inputs) => match next {
                Some(input) => pending.extend(input_action(&input, state, cache)),
                None => input_closed = true,
            },
            Some(action) = tasks.recv() => pending.push(action),
            () = tick(&mut animation) => changed = true,
        }

        // Handle every event that is already waiting, without waiting for more.
        loop {
            match timeout(Duration::ZERO, next_item(&mut inputs)).await {
                Ok(Some(input)) => pending.extend(input_action(&input, state, cache)),
                Ok(None) => {
                    input_closed = true;
                    break;
                }
                Err(_) => break,
            }
        }
        while let Ok(action) = tasks.try_recv() {
            pending.push(action);
        }

        let mut queue: VecDeque<Action> = pending.into();
        while let Some(action) = queue.pop_front() {
            log_task(state, catalog, &action);
            let result = update(state, action);
            changed |= result.changed;
            for effect in result.effects {
                match effect {
                    Effect::Quit => {
                        // The run was cancelled, so its thread ends soon. The store is dropped in
                        // that thread, before the terminal is restored (SC-014).
                        if let Some(waiter) = run_waiter.take() {
                            let _ = waiter.await;
                        }
                        return Ok(Summary {
                            exit: Exit::Quit,
                            frames,
                        });
                    }
                    Effect::Run(start) => {
                        run_waiter = crate::tasks::engine::start(jobs, start);
                    }
                    Effect::External(edit) => {
                        // The terminal is given back while the editor runs. The loop is blocked
                        // meanwhile, so no key is read by the workspace. The directory of the text
                        // is removed when the editor ends, in every case.
                        terminal::suspend_workspace();
                        let outcome = external_editor::command(
                            std::env::var("VISUAL").ok().as_deref(),
                            std::env::var("EDITOR").ok().as_deref(),
                        )
                        .and_then(|command| {
                            external_editor::edit(&edit.text, edit.suffix, &command, &dirs.tmp())
                        });
                        if let Err(error) = &outcome {
                            state.logger.record(
                                "editor_failed",
                                &[("reason", error.key().to_owned())],
                                &state.redactor,
                            );
                        }
                        if let Err(error) = terminal::resume_workspace() {
                            state.logger.record(
                                "terminal_failed",
                                &[("detail", error.to_string())],
                                &state.redactor,
                            );
                        }
                        let _ = terminal.clear();
                        queue.push_back(Action::ExternalEdited {
                            path: edit.path,
                            outcome,
                        });
                    }
                    Effect::Clipboard(copy) => {
                        let outcome = match copy.method {
                            crate::clipboard::Method::Native => native.write(&copy.text),
                            crate::clipboard::Method::Osc52(wrap) => {
                                crate::clipboard::write_osc52(&mut io::stdout(), &copy.text, wrap)
                                    .map_err(|error| error.to_string())
                            }
                            crate::clipboard::Method::Blocked => Ok(()),
                        };
                        if let Err(detail) = outcome {
                            // The text is never logged, only the reason of the failure.
                            state.logger.record(
                                "clipboard_failed",
                                &[("detail", detail.clone())],
                                &state.redactor,
                            );
                            state.set_status(
                                Level::Error,
                                Message::new("tui.error.clipboard", Vec::new()),
                            );
                        }
                    }
                    Effect::Load(slot) => crate::tasks::viewer::spawn_load(jobs, slot),
                    Effect::Search(slot) => crate::tasks::viewer::spawn_search(jobs, slot),
                    Effect::Git(slot) => crate::tasks::git::spawn(jobs, slot),
                    Effect::Files(job) => files::spawn(jobs, job),
                    Effect::Open(job) => files::spawn_open(jobs, job),
                    Effect::Save(request) => {
                        // The copy of the document is in memory, so it is cheap to take here.
                        if let Some(open) = state.workspace.as_ref().and_then(|w| w.open.as_ref()) {
                            let path = open.path.clone();
                            let document = open.document.clone();
                            files::spawn_save(jobs, path, document, request);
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
                        queue.push_back(Action::PreferencesSaved(failure));
                    }
                }
            }
        }
        if state.preferences.mouse != mouse_on {
            mouse_on = state.preferences.mouse;
            if let Err(error) = crate::terminal::set_mouse_capture(mouse_on) {
                state.logger.record(
                    "mouse_failed",
                    &[("detail", error.to_string())],
                    &state.redactor,
                );
            }
        }
        if changed {
            draw(terminal, state, catalog, theme, cache, &mut frames)?;
        }
        if input_closed {
            return Ok(Summary {
                exit: Exit::InputClosed,
                frames,
            });
        }
    }
}

/// Records an accepted message of a background task in the log (R3, FR-046). `update` does no
/// I/O, so the log is written here. A failed write gives a status message.
fn log_task(state: &mut AppState, catalog: &I18nCatalog, action: &Action) {
    let Action::Task {
        kind,
        generation,
        event,
    } = action
    else {
        return;
    };
    if !state.accepts(*kind, *generation) {
        return;
    }
    let entry = match event {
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
        TaskEvent::Failed { operation, message } => Some((
            "file_failed",
            vec![
                ("operation", (*operation).to_owned()),
                ("error", message.translate(catalog)),
            ],
        )),
        TaskEvent::SaveFailed(SaveFailure::Other(message)) => Some((
            "file_failed",
            vec![
                ("operation", "save".to_owned()),
                ("error", message.translate(catalog)),
            ],
        )),
        TaskEvent::Completed(_)
        | TaskEvent::Opened { .. }
        | TaskEvent::Renamed { .. }
        | TaskEvent::Environments { .. }
        | TaskEvent::Saved { .. }
        | TaskEvent::SaveFailed(_) => None,
        TaskEvent::GitFinished(outcome) => match &outcome.error {
            Some(message) => Some((
                "git_failed",
                vec![
                    ("action", outcome.op.name().to_owned()),
                    ("error", message.translate(catalog)),
                ],
            )),
            None => Some((
                "git_finished",
                vec![
                    ("action", outcome.op.name().to_owned()),
                    ("duration_ms", outcome.duration_ms.to_string()),
                ],
            )),
        },
        TaskEvent::RunEvent(_)
        | TaskEvent::Loaded(_)
        | TaskEvent::SearchProgress(_)
        | TaskEvent::SearchFinished(_) => None,
        TaskEvent::RunFinished(done) => done.log_entry(),
    };
    if let Some((event, values)) = entry
        && let Some(message) = state.logger.record(event, &values, &state.redactor)
    {
        state.set_status(Level::Error, message);
    }
}

/// Draws one frame, unless a panic happened.
fn draw<B>(
    terminal: &mut Terminal<B>,
    state: &AppState,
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
        assert_eq!(state.focus, crate::app::Focus::Response.next());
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
