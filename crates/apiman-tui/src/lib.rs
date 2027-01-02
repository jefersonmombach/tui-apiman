//! Interactive terminal workspace of tui-apiman.
//!
//! The crate depends on `apiman-core` and `apiman-engine` only. The CLI creates a `Launch` and
//! calls `run`. The protocols are not known here; they reach the workspace through the
//! registry of the engine.

use std::io::{self, IsTerminal};
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use apiman_core::collection::Collection;
use apiman_core::error::CoreError;
use apiman_core::git::GitClient;
use apiman_core::i18n::I18nCatalog;
use apiman_engine::options::RunOptions;
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::Message;
use crossterm::event::EventStream;
use futures_core::Stream;
use tokio::sync::mpsc;

use app::{AppState, Workspace};
use input::Input;
use log::{Level, Logger};
use paths::UserDirs;
use preferences::Preferences;
use render::layout::LayoutCache;
use render::theme::Theme;
use runtime::{Exit, InputSource, LoopContext};
use tasks::sign_in::{Pages, SignInTools};
use terminal::TerminalGuard;

#[doc(hidden)]
pub mod app;
#[doc(hidden)]
pub mod browser;
#[doc(hidden)]
pub mod clipboard;
#[doc(hidden)]
pub mod external_editor;
#[doc(hidden)]
pub mod input;
#[doc(hidden)]
pub mod log;
#[doc(hidden)]
pub mod memory;
#[doc(hidden)]
pub mod paths;
#[doc(hidden)]
pub mod preferences;
#[doc(hidden)]
pub mod remembered;
#[doc(hidden)]
pub mod render;
#[doc(hidden)]
pub mod runtime;
#[doc(hidden)]
pub mod tasks;
#[doc(hidden)]
pub mod terminal;
#[doc(hidden)]
pub mod text;
#[doc(hidden)]
pub mod viewer;

/// Everything the CLI gives to the workspace (tui-api.md).
pub struct Launch {
    pub registry: Arc<ExecutorRegistry>,
    pub catalog: I18nCatalog,
    /// The result of the first scan. An error appears in the workspace.
    pub collection: Result<Collection, CoreError>,
    /// The path that the user selected, for messages.
    pub collection_path: std::path::PathBuf,
    pub git: GitClient,
    /// The start flags. The workspace changes only the environment, the RAM limit, and `temp_dir`.
    pub options: RunOptions,
    pub preferences: Preferences,
    pub dirs: UserDirs,
    /// False for `--no-color`, `NO_COLOR`, or `TERM=dumb`.
    pub allow_color: bool,
    /// Warnings about the locale and the preferences.
    pub warnings: Vec<Message>,
}

/// Why the workspace could not run or ended with an error.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TuiError {
    /// Stdin or stdout is not a terminal. The terminal did not change.
    NotATerminal,
    Terminal {
        detail: String,
    },
    /// The panic hook already wrote the message.
    Panicked,
    /// A signal closed the workspace.
    Signal,
}

impl TuiError {
    /// The translation key of the message. `Panicked` and `Signal` have no message.
    pub fn key(&self) -> &'static str {
        match self {
            Self::NotATerminal => "tui.error.not_a_terminal",
            Self::Terminal { .. } => "tui.error.terminal",
            Self::Panicked => "tui.error.panicked",
            Self::Signal => "tui.error.signal",
        }
    }

    /// The values of the message.
    pub fn args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::Terminal { detail } => vec![("detail", detail.clone())],
            _ => Vec::new(),
        }
    }
}

/// Opens the workspace and blocks until the exit.
pub fn run(launch: Launch) -> Result<(), TuiError> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(TuiError::NotATerminal);
    }
    // The hook is registered before raw mode, so a panic at any point restores the terminal.
    let hook = terminal::install_panic_hook();
    let outcome = panic::catch_unwind(AssertUnwindSafe(|| workspace(launch)));
    hook.uninstall();
    match outcome {
        Ok(result) => result,
        Err(_) => Err(TuiError::Panicked),
    }
}

/// Runs the workspace until it ends. The terminal is restored when the guard drops.
fn workspace(launch: Launch) -> Result<(), TuiError> {
    let Launch {
        registry,
        catalog,
        collection,
        collection_path,
        git: _,
        mut options,
        preferences,
        dirs,
        allow_color,
        warnings,
    } = launch;
    let _ = collection_path;

    let failed = |error: io::Error| TuiError::Terminal {
        detail: error.to_string(),
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(failed)?;
    // The signals are registered before the terminal changes, so a signal at any time after the
    // start closes the workspace with its exit code (R3, FR-048).
    let signals = runtime.block_on(async { Signals::register() });

    // The state comes after the runtime. After a panic it is thus dropped first, which stops the
    // run and the Git action, and the runtime does not wait for them without an end.
    let mut state = AppState::new(preferences.clone());
    // The clipboard facts are read once, before the loop, so a copy never waits for a process.
    state.clipboard_env = crate::clipboard::environment_from_process();
    state.registry = registry;
    // The permanent warning of `--insecure` stays in the status bar (FR-054).
    state.tls_check_off = options.tls.allow_insecure_tls;
    state.logger = Logger::new(&dirs);
    let theme = Theme::new(allow_color && preferences.color, Theme::rich_from_env());
    let version = env!("CARGO_PKG_VERSION");
    state.logger.record(
        "workspace_started",
        &[("version", version.to_owned())],
        &state.redactor,
    );
    for warning in &warnings {
        state.logger.record(
            "start_warning",
            &[("error", warning.key.to_owned())],
            &state.redactor,
        );
    }
    if let Some(warning) = warnings.into_iter().next() {
        state.set_status(Level::Warning, warning);
    }
    match collection {
        Ok(collection) => {
            state.workspace = Some(Workspace::new(
                Arc::new(collection),
                options.environment.clone(),
            ));
        }
        Err(error) => {
            let message = Message::new(error.key(), error.args());
            let (event, values) = runtime::file_failed("scan", &message);
            state.logger.record(event, &values, &state.redactor);
            state.set_status(Level::Error, message);
        }
    }
    // The temporary directory of the runs is the one of the user (user-files.md). The CLI has
    // already chosen the RAM limit, with the flag before the preference (FR-055).
    options.temp_dir.get_or_insert_with(|| dirs.tmp());
    state.options = options;

    let mut guard = TerminalGuard::enter(preferences.mouse).map_err(failed)?;
    let mut terminal = TerminalGuard::backend().map_err(failed)?;
    let (jobs, mut tasks) = mpsc::unbounded_channel();
    let mut cache = LayoutCache::default();
    let mut clipboard = clipboard::System {
        native: clipboard::Native::default(),
        output: io::stdout(),
    };
    let tools = SignInTools {
        browser: Arc::new(browser::System(browser::Environment::from_process())),
        pages: Arc::new(Pages::new(&catalog)),
    };
    let summary = runtime
        .block_on(runtime::run_loop(
            &mut terminal,
            LoopContext {
                state: &mut state,
                catalog: &catalog,
                theme: &theme,
                cache: &mut cache,
                dirs: &dirs,
                jobs: &jobs,
                clipboard: &mut clipboard,
                sign_in: &tools,
                memory: &mut memory::System,
            },
            Inputs::new(),
            &mut tasks,
            signals.wait(),
        ))
        .map_err(failed);
    let reason = match &summary {
        Ok(summary) => format!("{:?}", summary.exit),
        Err(_) => "TerminalFailed".to_owned(),
    };
    state
        .logger
        .record("workspace_stopped", &[("reason", reason)], &state.redactor);
    // The responses of the last run can have files, and the messages that wait can hold them too.
    drop(state);
    drop(tasks);
    // A job of the blocking pool has ended or was stopped. A short wait lets it clean up (SC-014).
    runtime.shutdown_timeout(runtime::EXIT_WAIT);
    guard.suspend();
    match summary?.exit {
        Exit::Quit => Ok(()),
        Exit::Signal => Err(TuiError::Signal),
        Exit::Panicked => Err(TuiError::Panicked),
        Exit::InputClosed => Err(TuiError::Terminal {
            detail: "the input ended".to_owned(),
        }),
    }
}

/// The terminal events of crossterm as inputs. A key release, a focus change, and other events
/// that have no meaning here are dropped.
struct Inputs {
    /// `None` while an external program reads the terminal.
    events: Option<EventStream>,
}

impl Inputs {
    fn new() -> Self {
        Self {
            events: Some(EventStream::new()),
        }
    }
}

impl InputSource for Inputs {
    fn pause(&mut self) {
        self.events = None;
    }

    fn resume(&mut self) {
        self.events = Some(EventStream::new());
    }
}

impl Stream for Inputs {
    type Item = Input;

    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Input>> {
        use std::task::Poll;
        let Some(events) = self.events.as_mut() else {
            return Poll::Pending;
        };
        loop {
            match std::pin::Pin::new(&mut *events).poll_next(cx) {
                Poll::Ready(Some(Ok(event))) => {
                    if let Some(input) = input::convert(event) {
                        return Poll::Ready(Some(input));
                    }
                }
                Poll::Ready(Some(Err(_))) => {}
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// The signal streams of the workspace. They are created before the terminal changes.
#[cfg(unix)]
struct Signals(
    Option<(
        tokio::signal::unix::Signal,
        tokio::signal::unix::Signal,
        tokio::signal::unix::Signal,
    )>,
);

#[cfg(unix)]
impl Signals {
    /// Registers the interrupt, terminate, and hangup signals. It must run in the runtime.
    fn register() -> Self {
        use tokio::signal::unix::{SignalKind, signal};
        match (
            signal(SignalKind::interrupt()),
            signal(SignalKind::terminate()),
            signal(SignalKind::hangup()),
        ) {
            (Ok(interrupt), Ok(terminate), Ok(hangup)) => {
                Self(Some((interrupt, terminate, hangup)))
            }
            _ => Self(None),
        }
    }

    /// Completes when one of the signals arrives.
    async fn wait(self) {
        let Some((mut interrupt, mut terminate, mut hangup)) = self.0 else {
            std::future::pending::<()>().await;
            return;
        };
        loop {
            tokio::select! {
                // Ctrl+C in the external editor also sends the signal to this process (R12).
                _ = interrupt.recv() => if !terminal::suspended() { return },
                _ = terminate.recv() => return,
                _ = hangup.recv() => return,
            }
        }
    }
}

/// The signal streams of the workspace on other systems: Ctrl+C.
#[cfg(not(unix))]
struct Signals;

#[cfg(not(unix))]
impl Signals {
    fn register() -> Self {
        Self
    }

    async fn wait(self) {
        loop {
            let _ = tokio::signal::ctrl_c().await;
            if !terminal::suspended() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_refuses_to_start_without_a_terminal() {
        // The test process has no terminal on its standard streams, and the check comes first.
        if io::stdin().is_terminal() && io::stdout().is_terminal() {
            return;
        }
        let launch = Launch {
            registry: Arc::new(ExecutorRegistry::new()),
            catalog: I18nCatalog::english(),
            collection: Err(CoreError::NotFound {
                path: std::path::PathBuf::from("missing"),
            }),
            collection_path: std::path::PathBuf::from("missing"),
            git: GitClient::new(std::path::PathBuf::from("missing")),
            options: RunOptions::default(),
            preferences: Preferences::default(),
            dirs: UserDirs::default(),
            allow_color: true,
            warnings: Vec::new(),
        };
        assert_eq!(run(launch), Err(TuiError::NotATerminal));
    }

    #[test]
    fn each_error_has_a_key_in_the_tui_namespace() {
        for error in [
            TuiError::NotATerminal,
            TuiError::Terminal { detail: "x".into() },
            TuiError::Panicked,
            TuiError::Signal,
        ] {
            assert!(error.key().starts_with("tui.error."));
        }
        assert_eq!(
            TuiError::Terminal {
                detail: "broken".into()
            }
            .args(),
            vec![("detail", "broken".to_owned())]
        );
    }
}
