//! The engine thread (R3, R7). One run has its own thread with a current-thread runtime. The thread
//! keeps the responses in a store, and it gives back the session and the store when the run ends.
//! The user interface reads the results only after that, so the bodies never cross threads.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

use apiman_engine::event::RunEvent;
use apiman_engine::report::Message;
use tokio::sync::mpsc::UnboundedSender;

use apiman_core::collection::{Collection, RequestDocument};
use apiman_core::error::CoreError;
use apiman_core::redact::Redactor;
use apiman_core::response::ResponseModel;
use apiman_engine::error::EngineError;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::{RunReport, StepResult, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl, SessionRun};
use apiman_engine::session::{RunSession, StepObserver};

use crate::app::responses::{BodyState, ResponseStore, StoredResult};
use crate::app::runs::{RunDone, RunStart, id_of};
use crate::app::{Action, TaskEvent, TaskKind};
use crate::paths::create_private_dir;

/// What one run needs. The draft replaces the file of a request target (FR-069).
pub struct RunJob {
    pub registry: Arc<ExecutorRegistry>,
    pub collection: Arc<Collection>,
    pub target: RunTarget,
    pub draft: Option<Arc<RequestDocument>>,
    pub options: RunOptions,
    pub control: RunControl,
    pub session: RunSession,
    /// `None` for Send. Other runs keep at most this many bytes of bodies in total (FR-107).
    pub total_limit: Option<u64>,
}

/// The end of one run, given back to the user interface.
pub struct RunOutcome {
    pub report: Result<RunReport, EngineError>,
    pub session: RunSession,
    pub store: ResponseStore,
}

/// Starts a run from an effect. The messages of the run go to `jobs` as `Action::Task` values. The
/// returned handle waits for the thread, so the exit can wait for the run (SC-014).
pub fn start(
    jobs: &UnboundedSender<Action>,
    start: RunStart,
) -> Option<tokio::task::JoinHandle<()>> {
    let request = start.take()?;
    let generation = request.generation;
    let kind = TaskKind::Run;
    let events_to = jobs.clone();
    let events: Arc<dyn Fn(RunEvent) + Send + Sync> = Arc::new(move |event| {
        let _ = events_to.send(Action::Task {
            kind,
            generation,
            event: TaskEvent::RunEvent(event),
        });
    });
    let request = *request;
    let job = RunJob {
        registry: request.registry,
        collection: request.collection,
        target: request.target,
        draft: request.draft.map(Arc::new),
        options: request.options,
        control: RunControl {
            cancel: request.cancel,
            events: Some(events),
        },
        session: request.session,
        total_limit: request.total_limit,
    };
    let answers = jobs.clone();
    match spawn(job) {
        Ok(handle) => Some(tokio::task::spawn_blocking(move || {
            let event = match handle.join() {
                Ok(outcome) => TaskEvent::RunFinished(RunDone::new(outcome)),
                Err(_) => TaskEvent::Failed {
                    operation: "run",
                    message: Message::new("error.run.panicked", Vec::new()),
                },
            };
            let _ = answers.send(Action::Task {
                kind,
                generation,
                event,
            });
        })),
        Err(_) => {
            let _ = jobs.send(Action::Task {
                kind,
                generation,
                event: TaskEvent::Failed {
                    operation: "run",
                    message: Message::new("error.run.runtime", Vec::new()),
                },
            });
            None
        }
    }
}

/// What a new redactor of the session needs. The values are copies, so the job runs on another
/// thread while the user continues.
pub struct RedactorJob {
    pub generation: u64,
    pub registry: Arc<ExecutorRegistry>,
    pub collection: Arc<Collection>,
    pub options: RunOptions,
    pub session: RunSession,
    /// The open request, with its path in the collection.
    pub open: Option<(PathBuf, Box<RequestDocument>)>,
}

/// Builds the redactor on the blocking pool, because it reads the environment and the `.env`
/// files. Its answer is an `Action::Task`.
pub fn spawn_redactor(jobs: &UnboundedSender<Action>, job: RedactorJob) {
    let answers = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let _ = answers.send(Action::Task {
            kind: TaskKind::Redactor,
            generation: job.generation,
            event: TaskEvent::Redactor(Box::new(redactor(&job))),
        });
    });
}

/// The redactor of the session. A damaged file must not remove all masks, so a failed read leaves
/// out the environment first, and then the request.
pub fn redactor(job: &RedactorJob) -> Redactor {
    let runner = CollectionRunner::new(Arc::clone(&job.registry));
    let open = job.open.as_ref().and_then(|(path, document)| {
        Some((id_of(job.collection.items(), path)?, document.as_ref()))
    });
    let without_environment = RunOptions {
        environment: None,
        environment_file: None,
        dotenv_file: None,
        ..job.options.clone()
    };
    let attempts = [
        (open, &job.options),
        (open, &without_environment),
        (None, &without_environment),
    ];
    attempts
        .into_iter()
        .find_map(|(open, options)| {
            runner
                .redactor(&job.collection, open, options, &job.session)
                .ok()
        })
        .unwrap_or_else(|| crate::app::secrets::redactor(&[]))
}

/// Starts the run on its own thread.
pub fn spawn(job: RunJob) -> std::io::Result<JoinHandle<RunOutcome>> {
    thread::Builder::new()
        .name("apiman-engine".to_owned())
        .spawn(move || execute(job))
}

fn execute(job: RunJob) -> RunOutcome {
    let RunJob {
        registry,
        collection,
        target,
        draft,
        options,
        control,
        mut session,
        total_limit,
    } = job;
    // The first large response needs the directory. If this fails, the write of that response gives
    // the error of its step.
    if let Some(directory) = &options.temp_dir {
        let _ = create_private_dir(directory);
    }
    let mut observer = StoreObserver {
        store: ResponseStore::new(options.ram_limit, total_limit),
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => {
            return RunOutcome {
                report: Err(EngineError::Core(CoreError::Protocol {
                    key: "error.run.runtime",
                    args: Vec::new(),
                })),
                session,
                store: observer.store,
            };
        }
    };
    let report = runtime.block_on(async {
        let runner = CollectionRunner::new(registry);
        let run = SessionRun {
            collection: &collection,
            target,
            draft: draft.as_deref(),
            options: &options,
            control: &control,
        };
        runner
            .run_in_session(run, &mut session, &mut observer)
            .await
    });
    if let Ok(report) = &report {
        observer.store.attach_results(&report.steps);
    }
    RunOutcome {
        report,
        session,
        store: observer.store,
    }
}

/// Keeps each response in the store as its step ends. The RAM limit of the next body is the RAM
/// that the store has left.
struct StoreObserver {
    store: ResponseStore,
}

impl StepObserver for StoreObserver {
    fn ram_limit(&mut self) -> u64 {
        self.store.ram_left()
    }

    fn finished(
        &mut self,
        index: usize,
        status: StepStatus,
        response: Option<ResponseModel>,
        redactor: &Redactor,
    ) {
        let placeholder = StepResult {
            name: String::new(),
            path: String::new(),
            protocol: String::new(),
            status,
            response: None,
            assertions: Vec::new(),
            captures: Vec::new(),
            warnings: Vec::new(),
            error: None,
        };
        let (headers, body) = match response {
            Some(response) => (response.headers, BodyState::Kept(Arc::new(response.body))),
            None => (Vec::new(), BodyState::None),
        };
        self.store.push(StoredResult {
            index,
            result: placeholder,
            headers,
            body,
            redactor: Arc::new(redactor.clone()),
        });
    }
}
