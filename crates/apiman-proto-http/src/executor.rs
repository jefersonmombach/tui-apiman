//! The executor: deadline, connection use, TLS, proxies, redirects, cookies, and responses.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use apiman_core::error::CoreError;
use apiman_core::protocol::{BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::{RequestModel, RequestOptions};
use apiman_core::response::{ResponseBodyWriter, ResponseModel};
use hyper::body::{Body as _, Incoming};
use hyper::header::{self, HeaderValue};
use hyper::{HeaderMap, Method, Request};
use rustls::ClientConfig;
use rustls::pki_types::CertificateDer;
use url::Url;

use crate::auth;
use crate::body::{BodyPlan, UploadBody};
use crate::connect::{
    Link, Proxy, ProxyEnvironment, Resolver, SystemResolver, open_tunnel, tcp_connect,
};
use crate::cookies::CookieJar;
use crate::error;
use crate::files::FileScope;
use crate::payload::{DEFAULT_TIMEOUT, HeaderOrigin, HttpRequest, RequestHeader};
use crate::pool::{self, DriveFailure, IdleConnection, Pool, Route, drive};
use crate::redirect;
use crate::target;
use crate::tls::{
    self, ConfigCache, SettingsKey, TrustSettings, client_config, identity_paths,
    load_caller_identity, load_identity, load_system_roots, select_certificate,
};

/// The bytes of a followed redirect that the executor reads before it skips the rest.
const REDIRECT_BODY_LIMIT: usize = 64 * 1024;

/// Sends HTTP requests. Create one executor for each run that needs its own connections and
/// cookies.
pub struct HttpExecutor {
    /// Files outside the collection that the caller permits.
    permitted_paths: Vec<PathBuf>,
    /// Idle connections. The lock is never held across an await point.
    pool: Mutex<Pool<Link>>,
    resolver: Box<dyn Resolver>,
    /// The proxy variables, read once when the executor is created.
    proxy_env: ProxyEnvironment,
    /// TLS configurations. The lock is never held across an await point.
    configs: Mutex<ConfigCache>,
    /// The operating system certificates, read at the first HTTPS request.
    system_roots: OnceLock<Vec<CertificateDer<'static>>>,
    /// The cookies of this executor only.
    cookies: CookieJar,
}

impl HttpExecutor {
    /// Permits no path outside the collection.
    pub fn new() -> Self {
        Self::with_permitted_paths(std::iter::empty())
    }

    /// Also permits the given files and directories.
    pub fn with_permitted_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self::assemble(paths.into_iter().collect(), Box::new(SystemResolver))
    }

    /// Uses another resolver. Only the unit tests of this module need it.
    #[cfg(test)]
    fn with_resolver(resolver: Box<dyn Resolver>) -> Self {
        Self::assemble(Vec::new(), resolver)
    }

    fn assemble(permitted_paths: Vec<PathBuf>, resolver: Box<dyn Resolver>) -> Self {
        Self {
            permitted_paths,
            pool: Mutex::new(Pool::default()),
            resolver,
            proxy_env: ProxyEnvironment::from_env(),
            configs: Mutex::new(ConfigCache::default()),
            system_roots: OnceLock::new(),
            cookies: CookieJar::default(),
        }
    }

    fn idle(&self) -> MutexGuard<'_, Pool<Link>> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn configs(&self) -> MutexGuard<'_, ConfigCache> {
        self.configs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs one request. One deadline covers the checks, every redirect, and the body.
    async fn run(
        &self,
        request: &RequestModel,
        context: &ExecutionContext,
    ) -> Result<ResponseModel, CoreError> {
        if request.protocol != ProtocolKind::HTTP {
            return Err(error::unsupported_protocol(request.protocol.as_str()));
        }
        let timeout = request.options.timeout.unwrap_or(DEFAULT_TIMEOUT);
        let scope = FileScope::new(context.collection_root.as_deref(), &self.permitted_paths);
        let exchange = async {
            let checked = HttpRequest::build(request, &scope)?;
            self.exchange(&checked, &request.options, context, &scope)
                .await
        };
        match tokio::time::timeout(timeout, exchange).await {
            Ok(result) => result,
            Err(_elapsed) => Err(error::timeout(timeout.as_millis())),
        }
    }

    /// The steps of one request: the first send and each redirect. Dropping this future closes
    /// the open connection.
    async fn exchange(
        &self,
        checked: &HttpRequest,
        options: &RequestOptions,
        context: &ExecutionContext,
        scope: &FileScope,
    ) -> Result<ResponseModel, CoreError> {
        let base = context.collection_root.as_deref().unwrap_or(Path::new("."));
        let started = Instant::now();
        let mut step = checked.clone();
        let mut followed: u32 = 0;
        loop {
            let mut head = self.send_step(&step, options, base, scope).await?;
            if options.use_cookie_jar {
                let values = head
                    .headers
                    .get_all(header::SET_COOKIE)
                    .iter()
                    .filter_map(|value| value.to_str().ok());
                self.cookies.store(&step.url, values);
            }
            let status = head.status;
            let location = head
                .headers
                .get(header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            let follows =
                redirect::is_followed(status) && options.max_redirects > 0 && location.is_some();
            if !follows {
                return self.finish(head, started, context).await;
            }
            if followed >= options.max_redirects {
                return Err(error::redirect_limit(options.max_redirects));
            }
            // The body of a followed response is read only up to the limit. The connection
            // is kept only when the body ended within it.
            let complete = read_body(
                &mut head.connection,
                &mut head.incoming,
                &head.host,
                Some(REDIRECT_BODY_LIMIT),
                |_| Ok(()),
            )
            .await?;
            self.recycle(head.connection, &head.upload_finished, complete);

            let location = location.unwrap_or_default();
            let next_url = redirect::location(&step.url, &location)?;
            let cross_origin = redirect::is_cross_origin(&step.url, &next_url);
            let next = redirect::next_step(status, &step.method);
            step.headers.retain(|header| {
                redirect::keeps_header(header.origin, cross_origin)
                    && (next.keep_body || header.name != header::CONTENT_TYPE)
            });
            if !next.keep_body {
                step.body = BodyPlan::Empty;
            }
            step.method = next.method;
            step.url = next_url;
            followed += 1;
        }
    }

    /// Sends one step: it selects the route, gets a connection, sends the request, and returns
    /// the response head. The body is read by the caller.
    async fn send_step(
        &self,
        step: &HttpRequest,
        options: &RequestOptions,
        base: &Path,
        scope: &FileScope,
    ) -> Result<Head, CoreError> {
        let url = &step.url;
        let host = target::host_of(url).to_owned();
        let port = target::port_of(url);
        let secure = url.scheme() == "https";

        let proxy = self.proxy_for(url, options)?;
        let tls = if secure {
            Some(self.tls_config(options, base, &host, scope)?)
        } else {
            None
        };
        let route = Route {
            origin: (url.scheme().to_owned(), host.clone(), port),
            proxy: proxy.as_ref().map(|proxy| (proxy.host.clone(), proxy.port)),
            settings: tls.as_ref().map(|(key, _)| key.clone()),
        };
        // A plain request through a proxy names the target in absolute form, so the proxy reads
        // the authorization. A secure request uses the tunnel and the origin form.
        let form = match &proxy {
            Some(proxy) if !secure => RequestForm::Absolute(proxy.authorization.clone()),
            _ => RequestForm::Origin,
        };
        let dial = Dial {
            host: host.clone(),
            port,
            proxy,
            tls: tls.map(|(_, config)| config),
        };
        let headers = self.request_headers(step, options.use_cookie_jar)?;

        let mut connection = self.checkout(route, dial).await?;
        let body = step.body.stream();
        let upload_finished = body.finished_flag();
        let request = build_request(step, &headers, &host, body, form)?;

        let response = drive(
            &mut connection.driver,
            connection.sender.send_request(request),
        )
        .await
        .map_err(|failure| failure_error(failure, &host))?
        .map_err(|error| hyper_error(error, &host))?;
        let (parts, incoming) = response.into_parts();
        Ok(Head {
            connection,
            incoming,
            status: parts.status.as_u16(),
            headers: parts.headers,
            upload_finished,
            host,
        })
    }

    /// The headers of one step. With the cookie jar on, the stored cookies join the caller
    /// `Cookie` header, and the caller value wins for each name (FR-095).
    fn request_headers(
        &self,
        step: &HttpRequest,
        use_jar: bool,
    ) -> Result<Vec<RequestHeader>, CoreError> {
        if !use_jar {
            return Ok(step.headers.clone());
        }
        // Every caller `Cookie` header joins the stored cookies. A value that is not text is an
        // error, so no caller cookie is dropped without notice.
        let mut caller_values = Vec::new();
        for header in step
            .headers
            .iter()
            .filter(|header| header.name == header::COOKIE)
        {
            let text = header
                .value
                .to_str()
                .map_err(|_| error::invalid_header_value("Cookie"))?;
            caller_values.push(text);
        }
        let caller = (!caller_values.is_empty()).then(|| caller_values.join("; "));
        let mut headers: Vec<RequestHeader> = step
            .headers
            .iter()
            .filter(|header| header.name != header::COOKIE)
            .cloned()
            .collect();
        if let Some(value) = self.cookies.header(&step.url, caller.as_deref()) {
            let value =
                HeaderValue::from_str(&value).map_err(|_| error::invalid_header_value("Cookie"))?;
            headers.push(RequestHeader {
                name: header::COOKIE,
                value,
                origin: HeaderOrigin::FirstOriginOnly,
            });
        }
        Ok(headers)
    }

    /// Reads the rest of the final body, then returns the response. The connection goes back
    /// to the pool when the body and the upload are both complete.
    async fn finish(
        &self,
        mut head: Head,
        started: Instant,
        context: &ExecutionContext,
    ) -> Result<ResponseModel, CoreError> {
        // A write above the body limit fails, and the error stops the transfer.
        let mut writer = ResponseBodyWriter::new(context.ram_limit, context.temp_dir.as_deref())
            .with_body_limit(context.body_limit);
        let complete = read_body(
            &mut head.connection,
            &mut head.incoming,
            &head.host,
            None,
            |data| writer.write_chunk(data),
        )
        .await?;
        let body = writer.finish()?;
        let elapsed = started.elapsed();
        let headers = head
            .headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let status = u32::from(head.status);
        self.recycle(head.connection, &head.upload_finished, complete);
        Ok(ResponseModel::new(status, headers, elapsed, body))
    }

    /// Stores a connection that can take another request: the body and the upload are complete
    /// and the server kept the connection open.
    fn recycle(
        &self,
        connection: IdleConnection<Link>,
        upload_finished: &AtomicBool,
        complete: bool,
    ) {
        if complete && upload_finished.load(Ordering::Acquire) && !connection.sender.is_closed() {
            self.idle().put(connection, Instant::now());
        }
    }

    /// The proxy of a request. It is used only when the request asks for the system proxy. The
    /// proxy variables are checked then, also when the target does not need the proxy (FR-096).
    fn proxy_for(&self, url: &Url, options: &RequestOptions) -> Result<Option<Proxy>, CoreError> {
        if !options.use_system_proxy {
            return Ok(None);
        }
        let matcher = self.proxy_env.matcher()?;
        let uri: hyper::Uri = url.as_str().parse().map_err(|_| error::invalid_url())?;
        Ok(matcher.intercept(&uri).as_ref().map(Proxy::from_intercept))
    }

    /// The TLS settings and configuration of an HTTPS request. A cached configuration is reused
    /// when its settings key is equal (FR-052). The client certificate is the first one whose
    /// domain matches the host (FR-078).
    fn tls_config(
        &self,
        options: &RequestOptions,
        base: &Path,
        host: &str,
        scope: &FileScope,
    ) -> Result<(SettingsKey, Arc<ClientConfig>), CoreError> {
        let trust = TrustSettings {
            ca_path: options
                .ca_path
                .as_ref()
                .map(|path| path.display().to_string()),
            use_default_store: options.use_default_trust_store,
            allow_insecure: options.allow_insecure_tls,
        };
        // The caller certificate replaces the collection certificates (R11).
        let caller = options.caller_certificate.as_ref();
        let certificate = match caller {
            Some(_) => None,
            None => select_certificate(&options.client_certificates, host),
        };
        let files = match (caller, certificate) {
            (Some(caller), _) => Some((caller.certificate.clone(), caller.private_key.clone())),
            (None, Some(certificate)) => Some(identity_paths(certificate, scope)?),
            (None, None) => None,
        };
        let key = SettingsKey::new(
            &trust,
            base,
            files
                .as_ref()
                .map(|(certificate, key)| (certificate.as_path(), key.as_path())),
        );
        if let Some(config) = self.configs().get(&key) {
            return Ok((key, config));
        }
        let identity = match (caller, certificate) {
            (Some(caller), _) => Some(load_caller_identity(caller)?),
            (None, Some(certificate)) => Some(load_identity(certificate, scope)?),
            (None, None) => None,
        };
        let system: &[CertificateDer<'static>] = if trust.use_default_store {
            self.system_roots.get_or_init(load_system_roots).as_slice()
        } else {
            &[]
        };
        let config = client_config(&trust, base, system, host, identity.as_ref())?;
        self.configs().insert(key.clone(), Arc::clone(&config));
        Ok((key, config))
    }

    /// Takes an idle connection of the route, or opens a new one. A reused connection that is
    /// not ready is discarded.
    async fn checkout(&self, route: Route, dial: Dial) -> Result<IdleConnection<Link>, CoreError> {
        let idle = self.idle().take(&route, Instant::now());
        if let Some(mut connection) = idle {
            let ready = drive(&mut connection.driver, connection.sender.ready()).await;
            if matches!(ready, Ok(Ok(()))) {
                return Ok(connection);
            }
        }
        let link = self.connect(&dial).await?;
        let (sender, driver) = pool::open(link)
            .await
            .map_err(|error| hyper_error(error, &dial.host))?;
        Ok(IdleConnection {
            route,
            sender,
            driver,
            last_used: Instant::now(),
        })
    }

    /// Opens the TCP connection, through the proxy if there is one. A secure target gets a
    /// tunnel and then the TLS handshake.
    async fn connect(&self, dial: &Dial) -> Result<Link, CoreError> {
        let (host, port) = match &dial.proxy {
            Some(proxy) => (proxy.host.as_str(), proxy.port),
            None => (dial.host.as_str(), dial.port),
        };
        let stream = tcp_connect(self.resolver.as_ref(), host, port)
            .await
            .map_err(|error| match &dial.proxy {
                Some(proxy) => error::proxy(&proxy.host, proxy.port),
                None => error,
            })?;
        let stream = match &dial.proxy {
            Some(proxy) if dial.tls.is_some() => {
                open_tunnel(stream, &dial.host, dial.port, proxy).await?
            }
            _ => stream,
        };
        match &dial.tls {
            Some(config) => {
                let stream = tls::handshake(Arc::clone(config), &dial.host, stream).await?;
                Ok(Link::Tls(Box::new(stream)))
            }
            None => Ok(Link::Plain(stream)),
        }
    }
}

/// The response head of one step, with the connection that carries its body.
struct Head {
    connection: IdleConnection<Link>,
    incoming: Incoming,
    status: u16,
    headers: HeaderMap,
    upload_finished: Arc<AtomicBool>,
    host: String,
}

/// What one new connection needs to reach the target.
struct Dial {
    host: String,
    port: u16,
    proxy: Option<Proxy>,
    tls: Option<Arc<ClientConfig>>,
}

/// The form of the request line.
enum RequestForm {
    /// The path and query only, sent directly or through a tunnel.
    Origin,
    /// The full URL, sent to a proxy. The authorization of the proxy goes with it.
    Absolute(Option<HeaderValue>),
}

/// Reads the body frames of a response through its connection. The data goes to `sink`. With a
/// `limit`, reading stops once that many bytes have been read. The result is true when the body
/// ended.
async fn read_body(
    connection: &mut IdleConnection<Link>,
    incoming: &mut Incoming,
    host: &str,
    limit: Option<usize>,
    mut sink: impl FnMut(&[u8]) -> Result<(), CoreError>,
) -> Result<bool, CoreError> {
    let mut seen = 0_usize;
    loop {
        let frame = drive(
            &mut connection.driver,
            std::future::poll_fn(|cx| Pin::new(&mut *incoming).poll_frame(cx)),
        )
        .await
        .map_err(|failure| failure_error(failure, host))?;
        match frame {
            None => return Ok(true),
            Some(Err(error)) => return Err(hyper_error(error, host)),
            Some(Ok(frame)) => {
                if let Some(data) = frame.data_ref() {
                    seen += data.len();
                    sink(data)?;
                    if limit.is_some_and(|limit| seen >= limit) {
                        return Ok(false);
                    }
                }
            }
        }
    }
}

impl Default for HttpExecutor {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolExecutor for HttpExecutor {
    fn kind(&self) -> ProtocolKind {
        ProtocolKind::HTTP
    }

    fn execute<'a>(
        &'a self,
        request: &'a RequestModel,
        context: &'a ExecutionContext,
    ) -> BoxFuture<'a, Result<ResponseModel, CoreError>> {
        Box::pin(self.run(request, context))
    }

    fn derived_secrets(&self, request: &RequestModel) -> Vec<String> {
        auth::encoded_credentials(request.payload.get("auth"))
            .into_iter()
            .collect()
    }

    /// Deletes the cookies and the idle connections. The TLS configurations stay.
    fn clear_session(&self) {
        self.cookies.clear();
        self.idle().clear();
    }
}

/// Builds the `hyper` request: the request line, the headers of this step, and the body length.
/// `Host` comes from the URL when the headers have none.
fn build_request(
    step: &HttpRequest,
    headers: &[RequestHeader],
    host: &str,
    body: UploadBody,
    form: RequestForm,
) -> Result<Request<UploadBody>, CoreError> {
    let url = &step.url;
    let uri = match &form {
        RequestForm::Origin => {
            let mut target_text = url.path().to_owned();
            if let Some(query) = url.query() {
                target_text.push('?');
                target_text.push_str(query);
            }
            target_text.parse::<hyper::Uri>()
        }
        RequestForm::Absolute(_) => url.as_str().parse::<hyper::Uri>(),
    }
    .map_err(|_| error::invalid_url())?;
    let mut builder = Request::builder().method(step.method.clone()).uri(uri);
    let mut has_host = false;
    for header in headers {
        has_host |= header.name == header::HOST;
        builder = builder.header(header.name.clone(), header.value.clone());
    }
    if let RequestForm::Absolute(Some(authorization)) = &form {
        builder = builder.header(header::PROXY_AUTHORIZATION, authorization.clone());
    }
    let length = step.body.length();
    if length > 0
        || step.method == Method::POST
        || step.method == Method::PUT
        || step.method == Method::PATCH
    {
        builder = builder.header(header::CONTENT_LENGTH, length);
    }
    if !has_host {
        let value = match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_owned(),
        };
        let value = HeaderValue::from_str(&value).map_err(|_| error::invalid_url())?;
        builder = builder.header(header::HOST, value);
    }
    builder.body(body).map_err(|_| error::invalid_url())
}

/// The error of a driver failure. A connection that ended early is a transfer failure.
fn failure_error(failure: DriveFailure, host: &str) -> CoreError {
    match failure {
        DriveFailure::Connection(error) => hyper_error(error, host),
        DriveFailure::Ended => error::transport(host),
    }
}

/// Maps a `hyper` error. A body error from this crate keeps its own key (FR-027).
fn hyper_error(error: hyper::Error, host: &str) -> CoreError {
    use std::error::Error as _;
    if let Some(core) = error
        .source()
        .and_then(|source| source.downcast_ref::<CoreError>())
    {
        return core.clone();
    }
    error::transport(host)
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::path::Path;

    use apiman_core::protocol::{ExecutionContext, ProtocolExecutor};
    use apiman_core::yaml::parse::parse;

    use super::*;
    use crate::connect::LookupError;

    /// A resolver that never answers, so that only the deadline can end the request.
    struct NeverAnswers;

    impl Resolver for NeverAnswers {
        fn lookup<'a>(
            &'a self,
            _host: &'a str,
            _port: u16,
        ) -> BoxFuture<'a, Result<Vec<SocketAddr>, LookupError>> {
            Box::pin(std::future::pending())
        }
    }

    #[test]
    fn a_connect_that_never_finishes_gives_the_timeout_error() {
        let payload = "url: http://never.test/\n";
        let mut request = RequestModel::new("slow", ProtocolKind::HTTP);
        request.payload = parse(payload, Path::new("request.yml")).unwrap().node;
        request.options.timeout = Some(std::time::Duration::from_millis(100));
        let context = ExecutionContext {
            ram_limit: 1024,
            temp_dir: None,
            collection_root: None,
            body_limit: None,
        };
        let executor = HttpExecutor::with_resolver(Box::new(NeverAnswers));
        let error = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(executor.execute(&request, &context))
            .unwrap_err();
        assert_eq!(error.key(), "error.http.timeout");
        assert_eq!(error.args(), vec![("timeout_ms", "100".to_owned())]);
    }
}
