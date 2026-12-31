//! Runs requests in sequence.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use apiman_core::collection::{Collection, Defaults, IndexItem, ItemId, ItemKind, RequestDocument};
use apiman_core::error::FileWarning;
use apiman_core::protocol::ExecutionContext;
use apiman_core::redact::{REDACTED, Redactor};
use apiman_core::request::{ClientCertificate, RequestModel};
use apiman_core::response::ResponseModel;
use apiman_core::variables::dotenv::{DotenvValues, load_dotenv, load_dotenv_file};
use apiman_core::variables::environment::Variable;
use apiman_core::variables::{ResolveMode, VariableScopes};
use tokio::time::Instant;

use crate::assertion;
use crate::cancel::CancelToken;
use crate::error::EngineError;
use crate::event::RunEvent;
use crate::expression::{self, ResponseValues, value_text};
use crate::inherit::Inherited;
use crate::options::{RunOptions, RunTarget};
use crate::registry::ExecutorRegistry;
use crate::report::{
    AssertionResult, CaptureResult, Message, ResponseHeader, ResponseSummary, RunReport,
    SCHEMA_VERSION, StepResult, StepStatus, Summary,
};
use crate::session::{RunSession, StepObserver};

/// The timeout of a request that has no other timeout.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// The cancellation and the progress callback of a run.
#[derive(Clone, Default)]
pub struct RunControl {
    pub cancel: CancelToken,
    /// The callback runs on the engine task. It must not block.
    pub events: Option<Arc<dyn Fn(RunEvent) + Send + Sync>>,
}

impl RunControl {
    fn send(&self, event: impl FnOnce() -> RunEvent) {
        if let Some(events) = &self.events {
            events(event());
        }
    }
}

/// The result of one request that does not come from a run of a collection.
#[derive(Debug)]
pub struct SingleRun {
    pub report: RunReport,
    /// The response is not redacted.
    pub response: Option<ResponseModel>,
}

/// What one run in a session executes.
pub struct SessionRun<'a> {
    pub collection: &'a Collection,
    pub target: RunTarget,
    /// The open document. It replaces the file of the request target, and it is valid only
    /// for `RunTarget::Request`.
    pub draft: Option<&'a RequestDocument>,
    pub options: &'a RunOptions,
    pub control: &'a RunControl,
}

/// The observer of `run`. It keeps no response.
struct DropResponses {
    ram_limit: u64,
}

impl StepObserver for DropResponses {
    fn ram_limit(&mut self) -> u64 {
        self.ram_limit
    }

    fn finished(
        &mut self,
        _index: usize,
        _status: StepStatus,
        _response: Option<ResponseModel>,
        _redactor: &Redactor,
    ) {
    }
}

/// All secret values that the run knows.
#[derive(Default)]
struct Secrets {
    headers: Vec<String>,
    secrets: BTreeSet<String>,
    limited: BTreeSet<String>,
}

impl Secrets {
    fn new(options: &RunOptions) -> Self {
        Self {
            headers: options.sensitive_headers.clone(),
            ..Self::default()
        }
    }

    fn add(&mut self, scopes: &VariableScopes) {
        let values = scopes.redaction_values();
        self.secrets.extend(values.secrets);
        self.limited.extend(values.limited);
    }

    fn redactor(&self) -> Redactor {
        Redactor::new(&self.headers, &self.secrets, &self.limited)
    }
}

/// The start of a report.
struct Clock {
    started_at: u64,
    start: Instant,
}

impl Clock {
    fn start() -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        Self {
            started_at: since.map_or(0, milliseconds),
            start: Instant::now(),
        }
    }

    fn report(&self, name: String, warnings: &[FileWarning], steps: Vec<StepResult>) -> RunReport {
        RunReport {
            schema_version: SCHEMA_VERSION,
            name,
            status: Default::default(),
            started_at: self.started_at,
            duration_ms: milliseconds(self.start.elapsed()),
            summary: Summary::default(),
            warnings: warnings.iter().map(Message::from).collect(),
            steps,
        }
    }
}

fn milliseconds(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// A path with `/` between its parts, so that reports are equal on all platforms.
fn path_text(path: &Path) -> String {
    let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
    parts.join("/")
}

fn find<'a>(items: &'a [IndexItem], matches: &dyn Fn(&IndexItem) -> bool) -> Option<&'a IndexItem> {
    items.iter().find_map(|item| {
        if matches(item) {
            Some(item)
        } else {
            find(&item.children, matches)
        }
    })
}

/// The steps of the items, in run order: the requests, and the folders that the scan
/// could not read.
fn requests<'a>(items: &'a [IndexItem], result: &mut Vec<&'a IndexItem>) {
    for item in items {
        let unread = item.error.is_some() && item.children.is_empty();
        if item.kind == ItemKind::Request || unread {
            result.push(item);
        } else {
            requests(&item.children, result);
        }
    }
}

/// The name of the run and its steps.
fn select(
    collection: &Collection,
    target: RunTarget,
) -> Result<(&str, Vec<&IndexItem>), EngineError> {
    let (id, kind) = match target {
        RunTarget::Collection => {
            let mut steps = Vec::new();
            requests(collection.items(), &mut steps);
            return Ok((collection.name(), steps));
        }
        RunTarget::Folder(id) => (id, ItemKind::Folder),
        RunTarget::Request(id) => (id, ItemKind::Request),
    };
    let item = find(collection.items(), &|item| {
        item.id == id && item.kind == kind
    })
    .ok_or_else(|| EngineError::UnknownTarget {
        target: format!("{id:?}"),
    })?;
    let mut steps = Vec::new();
    requests(std::slice::from_ref(item), &mut steps);
    Ok((&item.name, steps))
}

/// The files that a run reads one time, before its first step.
struct Shared {
    defaults: Arc<Defaults>,
    environment: Vec<Variable>,
    certificates: Vec<ClientCertificate>,
    dotenv: DotenvValues,
    /// The warnings of the collection file and the environment file.
    warnings: Vec<FileWarning>,
}

impl Shared {
    fn load(collection: &Collection, options: &RunOptions) -> Result<Self, EngineError> {
        let defaults = collection.defaults()?;
        let mut warnings = defaults.warnings.clone();
        // A caller file replaces the environment name. An invalid file stops the run.
        let environment = match &options.environment_file {
            Some(path) => {
                let (environment, new) = collection.environment_from_file(path)?;
                warnings.extend(new);
                Some(environment)
            }
            None => options
                .environment
                .as_deref()
                .map(|name| collection.environment_with_warnings(name))
                .transpose()?
                .map(|(environment, new)| {
                    warnings.extend(new);
                    environment
                }),
        };
        let mut dotenv = load_dotenv(collection.root(), collection.access(), environment.as_ref())?;
        if let Some(path) = &options.dotenv_file {
            dotenv.merge(load_dotenv_file(path)?);
        }
        let environment = environment.unwrap_or_default();
        Ok(Self {
            defaults,
            environment: environment.variables,
            certificates: environment.client_certificates,
            dotenv,
            warnings,
        })
    }

    /// The scopes without the values of a request and its folders.
    fn scopes(&self, options: &RunOptions, captured: &BTreeMap<String, String>) -> VariableScopes {
        let mut scopes = VariableScopes::new(options.process_variables.clone(), |name| {
            std::env::var(name).ok()
        });
        scopes.overrides.clone_from(&options.overrides);
        scopes.environment.clone_from(&self.environment);
        scopes.dotenv.clone_from(&self.dotenv);
        scopes.collection.clone_from(&self.defaults.variables);
        for (name, value) in captured {
            scopes.capture(name, value);
        }
        scopes
    }
}

/// Runs requests with the executors of a registry.
pub struct CollectionRunner {
    registry: Arc<ExecutorRegistry>,
}

impl CollectionRunner {
    pub fn new(registry: Arc<ExecutorRegistry>) -> Self {
        Self { registry }
    }

    /// Runs a collection, a folder, or a request. It needs a Tokio runtime with the time
    /// driver.
    ///
    /// It returns an error only when the run cannot start. The report contains all
    /// failures of the steps.
    pub async fn run(
        &self,
        collection: &Collection,
        target: RunTarget,
        options: &RunOptions,
        control: &RunControl,
    ) -> Result<RunReport, EngineError> {
        let mut session = RunSession::default();
        let mut observer = DropResponses {
            ram_limit: options.ram_limit,
        };
        let run = SessionRun {
            collection,
            target,
            draft: None,
            options,
            control,
        };
        self.run_in_session(run, &mut session, &mut observer).await
    }

    /// Runs the steps of a session. The run starts with the captured values and the secrets
    /// of the session, and it keeps them at the end, also after a cancel.
    pub async fn run_in_session(
        &self,
        run: SessionRun<'_>,
        session: &mut RunSession,
        observer: &mut dyn StepObserver,
    ) -> Result<RunReport, EngineError> {
        let SessionRun {
            collection,
            target,
            draft,
            options,
            control,
        } = run;
        if draft.is_some() && !matches!(target, RunTarget::Request(_)) {
            return Err(EngineError::InvalidDraft);
        }
        let clock = Clock::start();
        let (name, items) = select(collection, target)?;
        let shared = Shared::load(collection, options)?;
        let mut secrets = Secrets::new(options);
        secrets.secrets.extend(session.secrets.iter().cloned());
        secrets.limited.extend(session.limited.iter().cloned());
        let mut captured = session.captured.clone();
        let mut warnings_of_run = shared.warnings.clone();
        secrets.add(&shared.scopes(options, &captured));
        control.send(|| RunEvent::RunStarted {
            total_steps: items.len(),
        });

        let mut steps = Vec::with_capacity(items.len());
        let mut stopped = false;
        for (index, item) in items.into_iter().enumerate() {
            let mut step = StepResult::new(
                item.name.clone(),
                path_text(&item.path),
                item.protocol
                    .as_ref()
                    .map(ToString::to_string)
                    .unwrap_or_default(),
            );
            if !stopped && !control.cancel.is_cancelled() {
                control.send(|| {
                    let mut started = step.clone();
                    started.finish(&secrets.redactor());
                    RunEvent::StepStarted {
                        index,
                        name: started.name,
                        path: started.path,
                    }
                });
                let ram_limit = observer.ram_limit();
                let response = self
                    .collection_step(
                        collection,
                        item,
                        draft,
                        &shared,
                        &mut captured,
                        &mut secrets,
                        &mut warnings_of_run,
                        options,
                        ram_limit,
                        control,
                        &mut step,
                    )
                    .await;
                step.redact(&secrets.redactor());
                stopped = options.stop_on_failure && step.status != StepStatus::Passed;
                observer.finished(index, step.status, response, &secrets.redactor());
            }
            control.send(|| {
                let mut result = Box::new(step.clone());
                result.finish(&secrets.redactor());
                RunEvent::StepFinished { index, result }
            });
            steps.push(step);
        }
        session.captured = captured;
        session.secrets = secrets.secrets.clone();
        session.limited = secrets.limited.clone();

        let mut report = clock.report(name.to_owned(), &warnings_of_run, steps);
        report.finish(&secrets.redactor(), control.cancel.is_cancelled());
        control.send(|| RunEvent::RunFinished {
            status: report.status,
            summary: report.summary,
        });
        Ok(report)
    }

    /// The values of the fields that the descriptor of the protocol marks as secret.
    fn field_secrets(&self, request: &RequestModel) -> Vec<String> {
        let Some(descriptor) = self.registry.descriptor(&request.protocol) else {
            return Vec::new();
        };
        descriptor
            .tabs()
            .iter()
            .flat_map(|tab| &tab.fields)
            .filter(|field| field.secret)
            .filter_map(|field| {
                let keys: Vec<&str> = field.payload_path.split('.').collect();
                request.payload.get_path(&keys)?.as_str().map(str::to_owned)
            })
            .collect()
    }

    /// The redactor of a session. It knows the secrets of the session, the environment,
    /// the `.env` files, the folders, and the client certificates. With a document, it also
    /// knows the variables and the certificates of that request.
    pub fn redactor(
        &self,
        collection: &Collection,
        document: Option<(ItemId, &RequestDocument)>,
        options: &RunOptions,
        session: &RunSession,
    ) -> Result<Redactor, EngineError> {
        let shared = Shared::load(collection, options)?;
        let mut secrets = Secrets::new(options);
        secrets.secrets.extend(session.secrets.iter().cloned());
        secrets.limited.extend(session.limited.iter().cloned());
        let mut scopes = shared.scopes(options, &session.captured);
        if let Some((id, document)) = document {
            let folders = collection.folder_defaults(id)?;
            scopes.folders = folders
                .iter()
                .map(|folder| folder.variables.clone())
                .collect();
            scopes.request.clone_from(&document.model().variables);
            // A value with a variable name is not a secret. The value of the variable is.
            secrets.secrets.extend(
                self.field_secrets(document.model())
                    .into_iter()
                    .filter(|value| !value.contains("{{")),
            );
            secrets.secrets.extend(
                document
                    .model()
                    .options
                    .client_certificates
                    .iter()
                    .filter_map(|certificate| certificate.passphrase.clone()),
            );
        }
        secrets.add(&scopes);
        secrets.secrets.extend(
            shared
                .certificates
                .iter()
                .filter_map(|certificate| certificate.passphrase.clone()),
        );
        Ok(secrets.redactor())
    }

    /// Runs one request model with the variables of the caller.
    ///
    /// The model can have a custom protocol. No defaults of a collection apply.
    pub async fn run_request(
        &self,
        request: &RequestModel,
        mut scopes: VariableScopes,
        options: &RunOptions,
        control: &RunControl,
    ) -> Result<SingleRun, EngineError> {
        let clock = Clock::start();
        let mut secrets = Secrets::new(options);
        secrets.add(&scopes);
        control.send(|| RunEvent::RunStarted { total_steps: 1 });
        let mut step = StepResult::new(
            request.name.clone(),
            path_text(&request.folder_path),
            request.protocol.to_string(),
        );
        let mut response = None;
        if !control.cancel.is_cancelled() {
            control.send(|| {
                let mut started = step.clone();
                started.finish(&secrets.redactor());
                RunEvent::StepStarted {
                    index: 0,
                    name: started.name,
                    path: started.path,
                }
            });
            response = self
                .execute(
                    request.clone(),
                    &mut scopes,
                    &mut BTreeMap::new(),
                    &mut secrets,
                    None,
                    options,
                    options.ram_limit,
                    control,
                    &mut step,
                )
                .await;
        }
        control.send(|| {
            let mut result = Box::new(step.clone());
            result.finish(&secrets.redactor());
            RunEvent::StepFinished { index: 0, result }
        });
        let mut report = clock.report(request.name.clone(), &[], vec![step]);
        report.finish(&secrets.redactor(), control.cancel.is_cancelled());
        control.send(|| RunEvent::RunFinished {
            status: report.status,
            summary: report.summary,
        });
        Ok(SingleRun { report, response })
    }

    /// Opens the file of one item, applies the defaults, and runs the request. A draft
    /// replaces the file. The response is returned, and it is not redacted.
    #[expect(clippy::too_many_arguments)]
    async fn collection_step(
        &self,
        collection: &Collection,
        item: &IndexItem,
        draft: Option<&RequestDocument>,
        shared: &Shared,
        captured: &mut BTreeMap<String, String>,
        secrets: &mut Secrets,
        run_warnings: &mut Vec<FileWarning>,
        options: &RunOptions,
        ram_limit: u64,
        control: &RunControl,
        step: &mut StepResult,
    ) -> Option<ResponseModel> {
        // A folder is a step only when the scan could not read it.
        if item.kind == ItemKind::Folder {
            step.status = StepStatus::Error;
            step.error = item.error.as_ref().map(Message::from);
            return None;
        }
        let loaded = collection.is_loaded(item.id);
        let opened = match draft {
            Some(draft) => Ok(Arc::new(draft.clone())),
            None => collection.open(item.id),
        };
        let prepared = opened.and_then(|document| {
            step.protocol = document.model().protocol.to_string();
            step.warnings = warnings(&document);
            let folders = collection.folder_defaults(item.id)?;
            for warning in folders.iter().flat_map(|folder| &folder.warnings) {
                if !run_warnings.contains(warning) {
                    run_warnings.push(warning.clone());
                }
            }
            let inherited = Inherited {
                collection: &shared.defaults,
                folders: &folders,
                caller_max_redirects: options.max_redirects,
            };
            let request = inherited.apply(&document, &shared.certificates)?;
            let mut scopes = shared.scopes(options, captured);
            scopes.request.clone_from(&request.variables);
            scopes.folders = folders.iter().map(|f| f.variables.clone()).collect();
            Ok((request, scopes))
        });
        // The run does not keep the documents that it opened.
        if !loaded && draft.is_none() {
            collection.unload(item.id);
        }
        match prepared {
            Ok((request, mut scopes)) => {
                secrets.add(&scopes);
                let root = Some(collection.root());
                self.execute(
                    request,
                    &mut scopes,
                    captured,
                    secrets,
                    root,
                    options,
                    ram_limit,
                    control,
                    step,
                )
                .await
            }
            Err(error) => {
                step.status = StepStatus::Error;
                step.error = Some(Message::from(&error));
                None
            }
        }
    }

    /// Resolves and sends one request, and then checks the response.
    #[expect(clippy::too_many_arguments)]
    async fn execute(
        &self,
        mut request: RequestModel,
        scopes: &mut VariableScopes,
        captured: &mut BTreeMap<String, String>,
        secrets: &mut Secrets,
        collection_root: Option<&Path>,
        options: &RunOptions,
        ram_limit: u64,
        control: &RunControl,
        step: &mut StepResult,
    ) -> Option<ResponseModel> {
        let fail = |step: &mut StepResult, error: &EngineError| {
            step.status = StepStatus::Error;
            step.error = Some(Message::from(error));
        };
        let executor = match self.registry.executor(&request.protocol) {
            Ok(executor) => executor,
            Err(error) => {
                fail(step, &error);
                return None;
            }
        };

        request.options.ca_path.clone_from(&options.tls.ca_path);
        request.options.use_default_trust_store = options.tls.use_default_trust_store;
        request.options.allow_insecure_tls = options.tls.allow_insecure_tls;
        request.options.use_cookie_jar = options.use_cookie_jar;
        // A caller setting can only turn these settings off or lower them.
        request.options.use_system_proxy &= options.use_system_proxy;
        if let Some(limit) = options.max_redirects {
            request.options.max_redirects = request.options.max_redirects.min(limit);
        }
        // The caller certificate replaces the other certificates. It is set before resolution,
        // so an undefined variable in an unused certificate causes no error (FR-083).
        if let Some(certificate) = &options.tls.client_certificate {
            request.options.caller_certificate = Some(certificate.clone());
            request.options.client_certificates.clear();
        }
        let mode = if options.strict_variables {
            ResolveMode::Strict
        } else {
            ResolveMode::KeepUndefined
        };
        let mut request = match scopes.resolve_request(&request, mode) {
            Ok(request) => request,
            Err(error) => {
                fail(step, &error.into());
                return None;
            }
        };
        let certificates = &request.options.client_certificates;
        secrets.secrets.extend(
            certificates
                .iter()
                .filter_map(|certificate| certificate.passphrase.clone()),
        );
        // A server can send the credentials of the request back (FR-118).
        secrets.secrets.extend(self.field_secrets(&request));
        secrets.secrets.extend(executor.derived_secrets(&request));

        // The lower value applies.
        let timeout = [request.options.timeout, options.timeout]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(DEFAULT_TIMEOUT);
        request.options.timeout = Some(timeout);
        let context = ExecutionContext {
            ram_limit,
            temp_dir: options.temp_dir.clone(),
            collection_root: collection_root.map(Path::to_path_buf),
        };
        // The end of this block drops the future of the executor.
        let outcome = tokio::select! {
            biased;
            () = control.cancel.cancelled() => None,
            outcome = tokio::time::timeout(timeout, executor.execute(&request, &context)) => {
                Some(outcome)
            }
        };
        let response = match outcome {
            None => {
                step.status = StepStatus::Cancelled;
                return None;
            }
            Some(Err(_)) => {
                let timeout_ms = milliseconds(timeout);
                fail(step, &EngineError::Timeout { timeout_ms });
                return None;
            }
            Some(Ok(Err(error))) => {
                fail(step, &error.into());
                return None;
            }
            Some(Ok(Ok(response))) => response,
        };

        step.response = Some(ResponseSummary {
            status_code: response.status,
            duration_ms: milliseconds(response.elapsed),
            byte_size: response.byte_size,
            headers: (!options.skip_all_headers).then(|| {
                response
                    .headers
                    .iter()
                    .map(|(name, value)| ResponseHeader {
                        name: name.clone(),
                        value: value.clone(),
                    })
                    .collect()
            }),
            body_on_disk: response.body.is_on_disk(),
        });
        check(
            &request,
            &response,
            scopes,
            captured,
            secrets,
            options.skip_all_headers,
            step,
        );
        Some(response)
    }
}

/// The maximum number of characters of `actual` that a step keeps during a run.
const KEPT_ACTUAL_CHARS: usize = 4096;

/// Evaluates the assertions, and then the captures.
fn check(
    request: &RequestModel,
    response: &ResponseModel,
    scopes: &mut VariableScopes,
    captured: &mut BTreeMap<String, String>,
    secrets: &mut Secrets,
    skip_all_headers: bool,
    step: &mut StepResult,
) {
    let values = ResponseValues::new(response);
    let redactor = secrets.redactor();
    for item in request.assertions.iter().filter(|a| !a.disabled) {
        let outcome = assertion::evaluate(item, &values);
        // A header assertion hides its values when the report omits all headers (FR-048).
        // Its expression stays visible.
        let sensitive = outcome
            .header
            .as_ref()
            .is_some_and(|header| skip_all_headers || redactor.is_sensitive_header(header));
        let mask = |text: String| {
            if sensitive { REDACTED.to_owned() } else { text }
        };
        let mut error = outcome.error.as_ref().map(Message::from);
        // A pattern is the expected value.
        if let Some(error) = &mut error {
            for (name, value) in &mut error.args {
                if *name == "pattern" {
                    *value = mask(std::mem::take(value));
                }
            }
        }
        step.assertions.push(AssertionResult {
            expression: item.expression.clone(),
            operator: item.operator.clone(),
            expected: item.value.clone().map(mask),
            actual: outcome.actual.map(mask),
            passed: error.is_none(),
            error,
        });
    }
    for item in request.captures.iter().filter(|c| !c.disabled) {
        let value = expression::parse(&item.expression).and_then(|target| {
            let value = values.get(&target, &item.expression)?;
            Ok(value_text(&value).into_owned())
        });
        let error = match value {
            Ok(value) => {
                scopes.capture(&item.variable, &value);
                captured.insert(item.variable.clone(), value);
                secrets.add(scopes);
                None
            }
            Err(error) => Some(Message::from(&error)),
        };
        step.captures.push(CaptureResult {
            variable: item.variable.clone(),
            passed: error.is_none(),
            error,
        });
    }
    // All secrets of this step are known now. A cut before the redaction could keep a
    // part of a secret.
    let redactor = secrets.redactor();
    for actual in step.assertions.iter_mut().filter_map(|a| a.actual.as_mut()) {
        let mut kept = redactor.text(actual).into_owned();
        if let Some((end, _)) = kept.char_indices().nth(KEPT_ACTUAL_CHARS) {
            kept.truncate(end);
        }
        *actual = kept;
    }
    let passed = step.assertions.iter().all(|a| a.passed) && step.captures.iter().all(|c| c.passed);
    step.status = if passed {
        StepStatus::Passed
    } else {
        StepStatus::Failed
    };
}

/// The warnings of a request file.
fn warnings(document: &apiman_core::collection::RequestDocument) -> Vec<Message> {
    let mut warnings: Vec<Message> = document.warnings().iter().map(Message::from).collect();
    let count = |key| {
        document
            .tree()
            .get_path(&["runtime", key])
            .and_then(apiman_core::yaml::Node::as_sequence)
            .map_or(0, <[_]>::len)
    };
    let path = || vec![("path", document.path().display().to_string())];
    if count("scripts") > 0 {
        warnings.push(Message::new("warning.script_not_run", path()));
    }
    // Each action that is not a capture is unsupported.
    if count("actions") > document.model().captures.len() {
        warnings.push(Message::new("warning.action_unsupported", path()));
    }
    warnings
}
