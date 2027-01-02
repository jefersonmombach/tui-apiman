//! The engine thread (R3, R7). One run has its own thread with a current-thread runtime. The thread
//! keeps the responses in a store, and it gives back the session and the store when the run ends.
//! The user interface reads the results only after that, so the bodies never cross threads.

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
use apiman_engine::oauth2::OAuth2InteractiveAuthorizer;
use apiman_engine::options::{RunOptions, RunTarget};
use apiman_engine::registry::ExecutorRegistry;
use apiman_engine::report::{RunReport, StepResult, StepStatus};
use apiman_engine::runner::{CollectionRunner, RunControl, SessionRun};
use apiman_engine::session::{RunSession, StepObserver};

use crate::app::responses::{BodyState, ResponseStore, StoredResult};
use crate::app::runs::{RunDone, RunStart};
use crate::app::token::{ItemCopy, TokenDone, TokenJob};
use crate::app::{Action, Slot, TaskEvent, TaskKind};
use crate::paths::create_private_dir;
use crate::tasks::sign_in::{Authorizer, SignInTools};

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
    /// Asks the user for a code. `None` gives an error when a request needs a sign-in.
    pub authorizer: Option<Arc<dyn OAuth2InteractiveAuthorizer>>,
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
    tools: &SignInTools,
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
        authorizer: Some(Arc::new(Authorizer::new(
            tools.clone(),
            jobs.clone(),
            kind,
            generation,
        ))),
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
    /// The open item with its unsaved edits.
    pub open: Option<ItemCopy>,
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
    let open = job.open.as_ref().and_then(ItemCopy::item);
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
                .item_redactor(&job.collection, open, options, &job.session)
                .ok()
        })
        .unwrap_or_else(|| crate::app::secrets::redactor(&[]))
}

/// Finds the effective authorization on the blocking pool, because it reads the files of the
/// environment. Its answer is an `Action::Task`.
pub fn spawn_authorization(jobs: &UnboundedSender<Action>, generation: u64, job: RedactorJob) {
    let answers = jobs.clone();
    tokio::task::spawn_blocking(move || {
        let Some(open) = &job.open else {
            return;
        };
        let Some(item) = open.item() else {
            return;
        };
        let runner = CollectionRunner::new(Arc::clone(&job.registry));
        let view = runner
            .authorization(item, &job.options, &job.session)
            .map_err(|error| Message::from(&error));
        let _ = answers.send(Action::Task {
            kind: TaskKind::Authorization,
            generation,
            event: TaskEvent::Authorization {
                path: open.path.clone(),
                view,
            },
        });
    });
}

/// Starts a token action on its own thread. Its answer is an `Action::Task`. The returned handle
/// waits for the thread, as the one of a run does.
pub fn start_token(
    jobs: &UnboundedSender<Action>,
    slot: Slot<TokenJob>,
    tools: &SignInTools,
) -> Option<tokio::task::JoinHandle<()>> {
    let job = slot.take()?;
    let generation = job.generation;
    let authorizer = Authorizer::new(tools.clone(), jobs.clone(), TaskKind::Token, generation);
    let answers = jobs.clone();
    let send = move |event| {
        let _ = answers.send(Action::Task {
            kind: TaskKind::Token,
            generation,
            event,
        });
    };
    let failed = |key| TaskEvent::Failed {
        operation: "token",
        message: Message::new(key, Vec::new()),
    };
    let thread = thread::Builder::new()
        .name("apiman-token".to_owned())
        .spawn(move || token_action(job, authorizer));
    match thread {
        Ok(handle) => Some(tokio::task::spawn_blocking(move || {
            send(match handle.join() {
                Ok(Some(done)) => TaskEvent::TokenFinished(Box::new(done)),
                Ok(None) => failed("error.run.runtime"),
                Err(_) => failed("error.run.panicked"),
            });
        })),
        Err(_) => {
            send(failed("error.run.runtime"));
            None
        }
    }
}

/// Runs the action. `None` means that the runtime of the thread did not start.
fn token_action(job: TokenJob, authorizer: Authorizer) -> Option<TokenDone> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let runner =
        CollectionRunner::new(Arc::clone(&job.registry)).with_authorizer(Arc::new(authorizer));
    let control = RunControl {
        cancel: job.cancel.clone(),
        events: None,
    };
    let result = match job.item.item() {
        Some(item) => runtime
            .block_on(runner.token_action(item, job.action, &job.options, &control, &job.session))
            .map_err(|error| Message::from(&error)),
        None => {
            let path = job.item.path.clone();
            let error = CoreError::NotFound { path };
            Err(Message::new(error.key(), error.args()))
        }
    };
    let action = job.action;
    let redactor = redactor(&RedactorJob {
        generation: job.generation,
        registry: job.registry,
        collection: Arc::clone(&job.item.collection),
        options: job.options,
        session: job.session,
        open: Some(job.item),
    });
    Some(TokenDone {
        action,
        result,
        redactor,
    })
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
        authorizer,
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
        let mut runner = CollectionRunner::new(registry);
        if let Some(authorizer) = authorizer {
            runner = runner.with_authorizer(authorizer);
        }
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

    fn token_attached(&mut self, index: usize) {
        self.store.mark_token(index);
    }
}
