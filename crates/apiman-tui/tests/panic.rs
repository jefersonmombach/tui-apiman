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
