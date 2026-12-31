//! A descriptor that panics while a request is drawn stops the drawing, and the panic is
//! reported as a flag of the terminal (FR-046, SC-009). The panic flag is process-wide, so this
//! file has one test only.

mod support;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use apiman_core::collection::{Collection, PathAccess};
use apiman_core::error::CoreError;
use apiman_core::protocol::{
    BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind, ProtocolUiDescriptor,
    TabDescriptor,
};
use apiman_core::request::RequestModel;
use apiman_core::response::ResponseModel;
use apiman_engine::registry::ExecutorRegistry;
use apiman_tui::app::{Action, AppState, Effect, Workspace, update};
use apiman_tui::preferences::Preferences;
use apiman_tui::tasks::files::execute_open;
use apiman_tui::terminal;
use support::Screen;

/// A descriptor whose tabs cannot be built.
struct Broken;

impl ProtocolUiDescriptor for Broken {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn label_key(&self) -> &'static str {
        "tui.protocol.fake"
    }

    fn tabs(&self) -> &[TabDescriptor] {
        panic!("the descriptor failed while the request was drawn")
    }
}

struct Idle;

impl ProtocolExecutor for Idle {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn execute<'a>(
        &'a self,
        _request: &'a RequestModel,
        _context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
        Box::pin(std::future::ready(Err(CoreError::Protocol {
            key: "error.fake.not_run",
            args: Vec::new(),
        })))
    }
}

#[test]
fn a_panic_while_a_request_is_drawn_stops_the_drawing() {
    let _hook = terminal::install_panic_hook();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("opencollection.yml"), "info:\n  name: P\n").unwrap();
    std::fs::write(
        dir.path().join("one.yml"),
        "info:\n  name: One\n  type: http\n\nhttp:\n  method: GET\n  url: https://p.test\n",
    )
    .unwrap();
    let collection = Collection::scan(dir.path(), &PathAccess::default()).unwrap();
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(Arc::new(Idle), Arc::new(Broken))
        .unwrap();
    let mut state = AppState::new(Preferences::default());
    state.registry = Arc::new(registry);
    state.workspace = Some(Workspace::new(Arc::new(collection), None));
    let effects = update(
        &mut state,
        Action::OpenRequest(std::path::PathBuf::from("one.yml")),
    )
    .effects;
    for effect in effects {
        if let Effect::Open(job) = effect {
            let generation = job.generation;
            let event = execute_open(&job);
            update(
                &mut state,
                Action::Task {
                    kind: apiman_tui::app::TaskKind::Open,
                    generation,
                    event,
                },
            );
        }
    }

    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let mut screen = Screen::new(80, 24, state);
        screen.drive(Vec::new());
    }));
    assert!(outcome.is_err(), "the descriptor panic must reach the loop");
    assert!(terminal::panicked(), "the panic flag must be set");
}

/// The child of the pseudo-terminal test. It runs the workspace with a descriptor that panics,
/// and it exits with the code of a panic (exit code 1, R4).
#[cfg(unix)]
fn child_workspace() -> ! {
    use apiman_core::collection::{Collection, PathAccess};
    use apiman_core::git::GitClient;
    use apiman_core::i18n::I18nCatalog;
    use apiman_tui::TuiError;
    use apiman_tui::paths::UserDirs;
    let root = std::path::PathBuf::from(std::env::var_os("APIMAN_PTY_DIR").unwrap());
    let collection = Collection::scan(&root, &PathAccess::default());
    let mut registry = ExecutorRegistry::new();
    registry
        .register_with_descriptor(Arc::new(Idle), Arc::new(Broken))
        .unwrap();
    // The test of the engine thread uses the fake protocol, whose executor can panic.
    let engine = root.join("panic.yml").exists();
    let mut options = apiman_engine::options::RunOptions::default();
    let mut preferences = Preferences::default();
    if engine {
        registry = support::fake::registry();
        options.ram_limit = 1024;
        preferences.ram_limit = 1024;
    }
    let dirs = UserDirs {
        cache: Some(root.join("cache")),
        ..UserDirs::default()
    };
    let launch = apiman_tui::Launch {
        registry: Arc::new(registry),
        catalog: I18nCatalog::english(),
        collection,
        collection_path: root.clone(),
        git: GitClient::new(root),
        options,
        preferences,
        dirs,
        allow_color: false,
        warnings: Vec::new(),
    };
    let code = match apiman_tui::run(launch) {
        Ok(()) => 0,
        Err(TuiError::Panicked) => 1,
        Err(_) => 1,
    };
    std::process::exit(code);
}

/// A panic on the UI thread restores the terminal, writes the error and the stack trace, and
/// exits with code 1 (SC-006, R4). The test starts its own program again on a pseudo-terminal.
#[cfg(unix)]
#[test]
fn a_panic_on_the_ui_thread_restores_the_terminal_and_exits_with_one() {
    if std::env::var_os("APIMAN_PTY_CHILD").is_some() {
        child_workspace();
    }
    use std::time::Duration;
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("opencollection.yml"),
        "info:\n  name: P\n",
    )
    .unwrap();
    std::fs::write(
        directory.path().join("one.yml"),
        "info:\n  name: One\n  type: http\n\nhttp:\n  method: GET\n  url: https://p.test\n",
    )
    .unwrap();
    let test_name = "a_panic_on_the_ui_thread_restores_the_terminal_and_exits_with_one";
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("APIMAN_PTY_CHILD", "1")
        .env("APIMAN_PTY_DIR", directory.path());
    let mut terminal = support::pty::Terminal::spawn(command);
    terminal.wait_for_text("Collection", Duration::from_secs(15));
    // Enter opens the request, and the descriptor panics while the editor is drawn.
    terminal.type_bytes(b"\r");
    let status = terminal
        .wait_for_exit(Duration::from_secs(15))
        .expect("the program ends after the panic");
    assert_eq!(status.code(), Some(1));
    let output = String::from_utf8_lossy(&terminal.read_all()).into_owned();
    assert!(
        output.contains("\x1b[?1049l"),
        "the alternate screen is not left: {output}"
    );
    assert!(
        output.contains("the descriptor failed while the request was drawn"),
        "the error text is missing: {output}"
    );
    assert!(output.contains("panicked"), "{output}");
    let after = terminal.current_mode();
    assert_eq!(after.local_modes, terminal.initial_mode.local_modes);
}

/// A panic of an executor on the engine thread closes the workspace too. The step before it left a
/// body in a file, and the exit deletes that file (SC-006, SC-014).
#[cfg(unix)]
#[test]
fn a_panic_on_the_engine_thread_restores_the_terminal_and_leaves_no_file() {
    if std::env::var_os("APIMAN_PTY_CHILD").is_some() {
        child_workspace();
    }
    use std::time::Duration;
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    std::fs::write(root.join("opencollection.yml"), "info:\n  name: P\n").unwrap();
    let text = support::fake::request_text;
    std::fs::write(root.join("a.yml"), text("size-64")).unwrap();
    std::fs::write(root.join("b.yml"), text("wait-1500")).unwrap();
    std::fs::write(root.join("panic.yml"), text("panic")).unwrap();
    let test_name = "a_panic_on_the_engine_thread_restores_the_terminal_and_leaves_no_file";
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", test_name, "--nocapture", "--test-threads=1"])
        .env("APIMAN_PTY_CHILD", "1")
        .env("APIMAN_PTY_DIR", root);
    let mut terminal = support::pty::Terminal::spawn(command);
    terminal.wait_for_text("Collection", Duration::from_secs(15));
    terminal.type_bytes(b"\x1b[17~"); // F6 runs the collection.
    let tmp = root.join("cache").join("tmp");
    let files = || std::fs::read_dir(&tmp).map_or(0, Iterator::count);
    let started = std::time::Instant::now();
    while files() == 0 {
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "no file in {tmp:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    let status = terminal
        .wait_for_exit(Duration::from_secs(15))
        .expect("the program ends after the panic");
    assert_eq!(status.code(), Some(1));
    let output = String::from_utf8_lossy(&terminal.read_all()).into_owned();
    assert!(output.contains("the executor failed"), "{output}");
    assert!(output.contains("\x1b[?1049l"), "{output}");
    assert_eq!(
        terminal.current_mode().local_modes,
        terminal.initial_mode.local_modes
    );
    assert_eq!(files(), 0, "a temporary file stays");
}
