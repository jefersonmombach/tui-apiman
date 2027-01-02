//! Runs requests in sequence.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use apiman_core::auth::{AuthError, is_secret_parameter};
use apiman_core::collection::{
    Collection, Defaults, DefaultsDocument, IndexItem, ItemId, ItemKind, RequestDocument,
    prefix_key,
};
use apiman_core::error::{CoreError, FileWarning};
use apiman_core::protocol::{ExecutionContext, FieldDescriptor, ProtocolKind};
use apiman_core::redact::{REDACTED, Redactor};
use apiman_core::request::{ClientCertificate, RequestModel};
use apiman_core::response::ResponseModel;
use apiman_core::variables::dotenv::{DotenvValues, load_dotenv, load_dotenv_file};
use apiman_core::variables::environment::Variable;
use apiman_core::variables::{ResolveMode, VariableScopes, contains_token};
use apiman_core::yaml::Node;
use tokio::time::Instant;

use crate::assertion;
use crate::cancel::CancelToken;
use crate::error::EngineError;
use crate::event::RunEvent;
use crate::expression::{self, ResponseValues, value_text};
use crate::inherit::{AuthSource, Inherited};
use crate::oauth2::{
    self, FailedCalls, NonInteractiveAuthorizer, OAuth2InteractiveAuthorizer, TokenAction,
    TokenKey, TokenOutcome, TokenSteps, TokenStore,
};
use crate::options::{RunOptions, RunTarget};
use crate::registry::ExecutorRegistry;
use crate::report::{
    AssertionResult, CaptureResult, Message, ResponseHeader, ResponseSummary, RunReport,
    SCHEMA_VERSION, StepResult, StepStatus, Summary,
};
use crate::secrets::Secrets;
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

/// The item of an authorization action. The unsaved content of the document applies.
#[derive(Clone, Copy)]
pub enum AuthItem<'a> {
    Request {
        collection: &'a Collection,
        id: ItemId,
        document: &'a RequestDocument,
    },
    Folder {
        collection: &'a Collection,
        id: ItemId,
        document: &'a DefaultsDocument,
    },
    Collection {
        collection: &'a Collection,
        document: &'a DefaultsDocument,
    },
}

/// The effective authorization of one item.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AuthView {
    /// The name of the item that has the configuration. `None` means the item itself.
    pub inherited_from: Option<String>,
    /// `None` when the effective authorization is not OAuth 2.0 or is not valid.
    pub key: Option<TokenKey>,
    /// Why the configuration is not valid.
    pub problem: Option<Message>,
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

    /// The custom token prefix of an item.
    fn prefix(&self, item: &Path) -> Option<String> {
        self.defaults.token_prefixes.get(&prefix_key(item)).cloned()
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

/// A request with the defaults of its folders and its collection, before the resolution.
struct Prepared {
    request: RequestModel,
    scopes: VariableScopes,
    /// The item that has the effective authentication section, if it is not the item itself.
    inherited_from: Option<String>,
    /// The custom token prefix of the item that has the section.
    prefix: Option<String>,
}

/// The token data that the steps of one run share.
struct TokenRun<'a> {
    /// The custom token prefix for this step.
    prefix: Option<String>,
    failed: &'a mut FailedCalls,
    /// Called before the send of a request with a token.
    attached: &'a mut (dyn FnMut() + Send),
}

/// Runs requests with the executors of a registry.
pub struct CollectionRunner {
    registry: Arc<ExecutorRegistry>,
    authorizer: Arc<dyn OAuth2InteractiveAuthorizer>,
}

/// Sets the options of the caller. No collection file can contain them.
fn apply_options(request: &mut RequestModel, options: &RunOptions) {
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
}

/// The timeout of a request. The lower value applies.
fn timeout_of(request: &RequestModel, options: &RunOptions) -> Duration {
    [request.options.timeout, options.timeout]
        .into_iter()
        .flatten()
        .min()
        .unwrap_or(DEFAULT_TIMEOUT)
}

fn resolve_mode(options: &RunOptions) -> ResolveMode {
    if options.strict_variables {
        ResolveMode::Strict
    } else {
        ResolveMode::KeepUndefined
    }
}

/// The passphrases of the client certificates of a request.
fn passphrases(certificates: &[ClientCertificate]) -> impl Iterator<Item = String> {
    certificates
        .iter()
        .filter_map(|certificate| certificate.passphrase.clone())
}

/// Removes the authentication section from a request if its type is OAuth 2.0. The executor
/// never receives this type.
fn take_oauth2(request: &mut RequestModel) -> Option<Node> {
    let section = request
        .payload
        .get("auth")
        .filter(|auth| oauth2::is_oauth2(auth))?;
    let section = section.clone();
    if let Node::Mapping(entries) = &mut request.payload {
        entries.retain(|(key, _)| key != "auth");
    }
    Some(section)
}

impl CollectionRunner {
    pub fn new(registry: Arc<ExecutorRegistry>) -> Self {
        Self {
            registry,
            authorizer: Arc::new(NonInteractiveAuthorizer),
        }
    }

    /// Sets the authorizer for a grant type that needs a user. Without it, such a request fails
    /// immediately.
    pub fn with_authorizer(mut self, authorizer: Arc<dyn OAuth2InteractiveAuthorizer>) -> Self {
        self.authorizer = authorizer;
        self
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
        let mut secrets = Secrets::of_session(options, session);
        let mut captured = session.captured.clone();
        // A failed token call is not repeated in this run (FR-061 of feature 006).
        let mut failed = FailedCalls::new();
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
                let mut attached = || observer.token_attached(index);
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
                        &mut failed,
                        &mut attached,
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

    /// The values of the fields that the descriptor of the protocol marks as secret, and the
    /// values of the list entries with a secret name.
    fn field_secrets(&self, request: &RequestModel) -> Vec<String> {
        let Some(descriptor) = self.registry.descriptor(&request.protocol) else {
            return Vec::new();
        };
        let fields: Vec<&FieldDescriptor> = descriptor
            .tabs()
            .iter()
            .flat_map(|tab| &tab.fields)
            .collect();
        let node = |field: &&FieldDescriptor| {
            let keys: Vec<&str> = field.payload_path.split('.').collect();
            request.payload.get_path(&keys)
        };
        let text = |node: &Node| node.as_str().map(str::to_owned);
        let values = fields
            .iter()
            .filter(|field| field.secret)
            .filter_map(|field| text(node(field)?));
        let entries = fields
            .iter()
            .filter(|field| field.credential_names)
            .filter_map(|field| node(field)?.as_sequence())
            .flatten()
            .filter(|entry| {
                let name = entry.get("name").and_then(Node::as_str);
                name.is_some_and(is_secret_parameter)
            })
            .filter_map(|entry| text(entry.get("value")?));
        values.chain(entries).collect()
    }

    /// The request, the scopes, and the source of the authentication of one item. A folder and
    /// a collection give a request without content that inherits their defaults.
    fn prepare(
        &self,
        item: AuthItem<'_>,
        shared: &mut Shared,
        options: &RunOptions,
        session: &RunSession,
    ) -> Result<Prepared, EngineError> {
        let empty;
        let (collection, id, document, own) = match item {
            AuthItem::Request {
                collection,
                id,
                document,
            } => (collection, Some(id), document, None),
            AuthItem::Folder {
                collection,
                id,
                document,
            } => {
                empty = inheriting_request();
                (collection, Some(id), &empty, Some(document))
            }
            AuthItem::Collection {
                collection,
                document,
            } => {
                shared.defaults = Arc::new(document.defaults()?);
                empty = inheriting_request();
                (collection, None, &empty, Some(document))
            }
        };
        let (items, mut folders) = match id {
            Some(id) => (collection.folders(id)?, collection.folder_defaults(id)?),
            None => (Vec::new(), Vec::new()),
        };
        // The unsaved content of the open folder replaces its file.
        if let (Some(document), Some(folder)) = (own, folders.first_mut()) {
            *folder = Arc::new(document.defaults()?);
        }
        let inherited = Inherited {
            collection: &shared.defaults,
            folders: &folders,
            caller_max_redirects: options.max_redirects,
        };
        let source = inherited.auth_source(document);
        let own_item = match source {
            Some(AuthSource::Own) | None => true,
            Some(AuthSource::Folder(index)) => index == 0 && own.is_some(),
            Some(AuthSource::Collection) => id.is_none(),
        };
        let unsaved = match own {
            Some(document) => document.token_prefix(),
            None => document.token_prefix(),
        };
        let path = match source {
            Some(AuthSource::Folder(index)) => items[index].path.clone(),
            Some(AuthSource::Collection) => PathBuf::new(),
            Some(AuthSource::Own) | None => {
                let item = id.and_then(|id| find(collection.items(), &|item| item.id == id));
                item.map(|item| item.path.clone()).unwrap_or_default()
            }
        };
        let prefix = match unsaved.filter(|_| own_item) {
            Some(prefix) => Some(prefix.to_owned()),
            None => shared.prefix(&path),
        };
        let inherited_from = match source {
            _ if own_item => None,
            Some(AuthSource::Folder(index)) => Some(items[index].name.clone()),
            _ => Some(collection.name().to_owned()),
        };
        let request = inherited.apply(document, &shared.certificates)?;
        let mut scopes = shared.scopes(options, &session.captured);
        scopes.request.clone_from(&request.variables);
        scopes.folders = folders.iter().map(|f| f.variables.clone()).collect();
        Ok(Prepared {
            request,
            scopes,
            inherited_from,
            prefix,
        })
    }

    /// The effective authorization of one item. It reads files and makes no network call.
    pub fn authorization(
        &self,
        item: AuthItem<'_>,
        options: &RunOptions,
        session: &RunSession,
    ) -> Result<AuthView, EngineError> {
        let mut shared = Shared::load(item.collection(), options)?;
        let mut prepared = self.prepare(item, &mut shared, options, session)?;
        let inherited_from = prepared.inherited_from;
        let Some(section) = take_oauth2(&mut prepared.request) else {
            return Ok(AuthView {
                inherited_from,
                ..AuthView::default()
            });
        };
        let (key, problem) =
            match oauth2::resolve(&section, prepared.prefix.as_deref(), &prepared.scopes) {
                Ok(config) => {
                    let key = TokenKey::new(options.environment.as_deref(), config);
                    (Some(key), None)
                }
                Err(error) => (None, Some(Message::from(&error))),
            };
        Ok(AuthView {
            inherited_from,
            key,
            problem,
        })
    }

    /// Gets or refreshes the token of one item, for an explicit action of the user.
    ///
    /// A cancel gives the error `error.oauth2.sign_in_cancelled`, and it changes no token.
    pub async fn token_action(
        &self,
        item: AuthItem<'_>,
        action: TokenAction,
        options: &RunOptions,
        control: &RunControl,
        session: &RunSession,
    ) -> Result<TokenOutcome, EngineError> {
        let collection = item.collection();
        let mut shared = Shared::load(collection, options)?;
        let Prepared {
            mut request,
            scopes,
            prefix,
            ..
        } = self.prepare(item, &mut shared, options, session)?;
        let section = take_oauth2(&mut request).ok_or(AuthError::NoToken)?;
        let config = oauth2::resolve(&section, prefix.as_deref(), &scopes)?;
        let key = TokenKey::new(options.environment.as_deref(), config);
        // Only the options of the request apply to a token call, so a problem in a different
        // part of the request is not an error here.
        request.headers.clear();
        request.assertions.clear();
        request.payload = Node::mapping();
        apply_options(&mut request, options);
        let mut request = scopes.resolve_request(&request, resolve_mode(options))?;
        let timeout = timeout_of(&request, options);
        request.options.timeout = Some(timeout);
        let mut secrets = Secrets::of_session(options, session);
        secrets.add(&scopes);
        let certificates = &request.options.client_certificates;
        secrets.secrets.extend(passphrases(certificates));
        let steps = TokenSteps {
            registry: &self.registry,
            authorizer: &*self.authorizer,
            secrets: &secrets,
            options: &request.options,
            collection_root: Some(collection.root()),
            timeout,
        };
        let outcome = tokio::select! {
            biased;
            () = control.cancel.cancelled() => Err(AuthError::SignInCancelled.into()),
            outcome = steps.act(&key, action) => outcome,
        };
        outcome.map_err(|error| masked(error, &secrets.redactor()))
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
        let item = document.map(|(id, document)| AuthItem::Request {
            collection,
            id,
            document,
        });
        self.item_redactor(collection, item, options, session)
    }

    /// The redactor of a session for an open item. It also knows the secrets of the effective
    /// authorization of the item, and the name of its token header.
    pub fn item_redactor(
        &self,
        collection: &Collection,
        item: Option<AuthItem<'_>>,
        options: &RunOptions,
        session: &RunSession,
    ) -> Result<Redactor, EngineError> {
        let mut shared = Shared::load(collection, options)?;
        let mut secrets = Secrets::of_session(options, session);
        let mut scopes = shared.scopes(options, &session.captured);
        if let Some(item) = item {
            let Prepared {
                mut request,
                scopes: item_scopes,
                prefix,
                ..
            } = self.prepare(item, &mut shared, options, session)?;
            scopes = item_scopes;
            // A value with a variable name is not a secret. The value of the variable is.
            let mut literal = self.field_secrets(&request);
            if let AuthItem::Request { document, .. } = item {
                literal.extend(self.field_secrets(document.model()));
                let certificates = &document.model().options.client_certificates;
                secrets.secrets.extend(passphrases(certificates));
            }
            literal.retain(|value| !contains_token(value));
            secrets.secrets.extend(literal);
            if let Some(section) = take_oauth2(&mut request)
                && let Ok(config) = oauth2::resolve(&section, prefix.as_deref(), &scopes)
            {
                secrets.secrets.extend(oauth2::config_secrets(&config));
                secrets
                    .headers
                    .extend(config.token_header().map(str::to_owned));
            }
        }
        secrets.add(&scopes);
        secrets.secrets.extend(passphrases(&shared.certificates));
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
        let mut secrets = Secrets::new(options, TokenStore::default());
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
                    TokenRun {
                        prefix: None,
                        failed: &mut FailedCalls::new(),
                        attached: &mut || {},
                    },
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
        failed: &mut FailedCalls,
        attached: &mut (dyn FnMut() + Send),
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
            let prefix = match inherited.auth_source(&document) {
                // The unsaved prefix of a draft comes first.
                Some(AuthSource::Own) | None => document
                    .token_prefix()
                    .map(str::to_owned)
                    .or_else(|| shared.prefix(&item.path)),
                Some(AuthSource::Folder(index)) => {
                    shared.prefix(&collection.folders(item.id)?[index].path)
                }
                Some(AuthSource::Collection) => shared.prefix(Path::new("")),
            };
            let request = inherited.apply(&document, &shared.certificates)?;
            let mut scopes = shared.scopes(options, captured);
            scopes.request.clone_from(&request.variables);
            scopes.folders = folders.iter().map(|f| f.variables.clone()).collect();
            Ok((request, scopes, prefix))
        });
        // The run does not keep the documents that it opened.
        if !loaded && draft.is_none() {
            collection.unload(item.id);
        }
        match prepared {
            Ok((request, mut scopes, prefix)) => {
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
                    TokenRun {
                        prefix,
                        failed,
                        attached,
                    },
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
        token_run: TokenRun<'_>,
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

        apply_options(&mut request, options);
        let section = take_oauth2(&mut request);
        let mut request = match scopes.resolve_request(&request, resolve_mode(options)) {
            Ok(request) => request,
            Err(error) => {
                fail(step, &error.into());
                return None;
            }
        };
        let certificates = &request.options.client_certificates;
        secrets.secrets.extend(passphrases(certificates));
        let timeout = timeout_of(&request, options);
        request.options.timeout = Some(timeout);

        // The token steps are not a part of the duration of the response (FR-024).
        if let Some(section) = section {
            let config = match oauth2::resolve(&section, token_run.prefix.as_deref(), scopes) {
                Ok(config) => config,
                Err(error) => {
                    fail(step, &error);
                    return None;
                }
            };
            let header = config.token_header().map(str::to_owned);
            secrets.headers.extend(header);
            let key = TokenKey::new(options.environment.as_deref(), config);
            let steps = TokenSteps {
                registry: &self.registry,
                authorizer: &*self.authorizer,
                secrets,
                options: &request.options,
                collection_root,
                timeout,
            };
            let fetch = key.config().auto_fetch || options.always_fetch_tokens;
            let warnings = &mut step.warnings;
            // The end of this block drops an active token call or sign-in.
            let token = tokio::select! {
                biased;
                () = control.cancel.cancelled() => None,
                token = steps.usable(&key, fetch, token_run.failed, warnings) => Some(token),
            };
            match token {
                None => {
                    step.status = StepStatus::Cancelled;
                    return None;
                }
                Some(Err(error)) => {
                    fail(step, &error);
                    return None;
                }
                Some(Ok(token)) => oauth2::attach(&mut request, key.config(), &token),
            }
            (token_run.attached)();
        }

        // A server can send the credentials of the request back (FR-118).
        secrets.secrets.extend(self.field_secrets(&request));
        secrets.secrets.extend(executor.derived_secrets(&request));

        let context = ExecutionContext {
            ram_limit,
            temp_dir: options.temp_dir.clone(),
            collection_root: collection_root.map(Path::to_path_buf),
            body_limit: None,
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

impl<'a> AuthItem<'a> {
    fn collection(&self) -> &'a Collection {
        match self {
            Self::Request { collection, .. }
            | Self::Folder { collection, .. }
            | Self::Collection { collection, .. } => collection,
        }
    }
}

/// The error of an executor without secrets, for example in an address.
fn masked(error: EngineError, redactor: &Redactor) -> EngineError {
    match error {
        EngineError::Core(CoreError::Protocol { key, mut args }) => {
            for (_, value) in &mut args {
                *value = redactor.text(value).into_owned();
            }
            CoreError::Protocol { key, args }.into()
        }
        other => other,
    }
}

/// A request without content. Its authentication is the one of its parent.
fn inheriting_request() -> RequestDocument {
    let mut request = RequestModel::new("", ProtocolKind::HTTP);
    request.payload = Node::Mapping(vec![(
        "auth".to_owned(),
        Node::string(apiman_core::auth::INHERIT),
    )]);
    RequestDocument::new(PathBuf::new(), request)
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
