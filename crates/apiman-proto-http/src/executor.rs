//! The executor: deadline, connection use, TLS, proxies, and response handling.
//!
//! Redirects and cookies are added by later steps of the plan.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use apiman_core::error::CoreError;
use apiman_core::protocol::{BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::{RequestModel, RequestOptions};
use apiman_core::response::{ResponseBodyWriter, ResponseModel};
use hyper::body::Body as _;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request};
use rustls::ClientConfig;
use rustls::pki_types::CertificateDer;
use url::Url;

use crate::body::UploadBody;
use crate::connect::{
    Link, Proxy, ProxyEnvironment, Resolver, SystemResolver, open_tunnel, tcp_connect,
};
use crate::error;
use crate::files::FileScope;
use crate::payload::{DEFAULT_TIMEOUT, HttpRequest};
use crate::pool::{self, DriveFailure, IdleConnection, Pool, Route, drive};
use crate::target;
use crate::tls::{
    self, ConfigCache, SettingsKey, TrustSettings, client_config, identity_paths, load_identity,
    load_system_roots, select_certificate,
};

/// Sends HTTP requests. Create one executor for each run that needs its own connections.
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
        }
    }

    fn idle(&self) -> MutexGuard<'_, Pool<Link>> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn configs(&self) -> MutexGuard<'_, ConfigCache> {
        self.configs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs one request. One deadline covers the checks and the whole exchange.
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

    /// The steps of one request. Dropping this future closes its connection.
    async fn exchange(
        &self,
        checked: &HttpRequest,
        options: &RequestOptions,
        context: &ExecutionContext,
        scope: &FileScope,
    ) -> Result<ResponseModel, CoreError> {
        let url = &checked.url;
        let host = target::host_of(url).to_owned();
        let port = target::port_of(url);
        let secure = url.scheme() == "https";
        let base = context.collection_root.as_deref().unwrap_or(Path::new("."));
        let started = Instant::now();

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

        let mut connection = self.checkout(route, dial).await?;
        let body = checked.body.stream();
        let upload_finished = body.finished_flag();
        let request = build_request(checked, &host, body, form)?;

        let response = drive(
            &mut connection.driver,
            connection.sender.send_request(request),
        )
        .await
        .map_err(|failure| failure_error(failure, &host))?
        .map_err(|error| hyper_error(error, &host))?;
        let (parts, mut incoming) = response.into_parts();

        let mut writer = ResponseBodyWriter::new(context.ram_limit, context.temp_dir.as_deref());
        loop {
            let frame = drive(
                &mut connection.driver,
                std::future::poll_fn(|cx| Pin::new(&mut incoming).poll_frame(cx)),
            )
            .await
            .map_err(|failure| failure_error(failure, &host))?;
            match frame {
                None => break,
                Some(Err(error)) => return Err(hyper_error(error, &host)),
                Some(Ok(frame)) => {
                    if let Some(data) = frame.data_ref() {
                        writer.write_chunk(data)?;
                    }
                }
            }
        }
        let body = writer.finish()?;
        let elapsed = started.elapsed();
        let headers = parts
            .headers
            .iter()
            .map(|(name, value)| {
                (
                    name.as_str().to_owned(),
                    String::from_utf8_lossy(value.as_bytes()).into_owned(),
                )
            })
            .collect();
        let status = u32::from(parts.status.as_u16());

        // Only a finished upload on a connection that stays open can serve another request.
        if upload_finished.load(Ordering::Acquire) && !connection.sender.is_closed() {
            self.idle().put(connection, Instant::now());
        }
        Ok(ResponseModel::new(status, headers, elapsed, body))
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
    ) -> Result<(SettingsKey, std::sync::Arc<ClientConfig>), CoreError> {
        let trust = TrustSettings {
            ca_path: options
                .ca_path
                .as_ref()
                .map(|path| path.display().to_string()),
            use_default_store: options.use_default_trust_store,
            allow_insecure: options.allow_insecure_tls,
        };
        let certificate = select_certificate(&options.client_certificates, host);
        let files = certificate
            .map(|certificate| identity_paths(certificate, scope))
            .transpose()?;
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
        let identity = match certificate {
            Some(certificate) => Some(load_identity(certificate, scope)?),
            None => None,
        };
        let system: &[CertificateDer<'static>] = if trust.use_default_store {
            self.system_roots.get_or_init(load_system_roots).as_slice()
        } else {
            &[]
        };
        let config = client_config(&trust, base, system, host, identity.as_ref())?;
        self.configs()
            .insert(key.clone(), std::sync::Arc::clone(&config));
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
                let stream =
                    tls::handshake(std::sync::Arc::clone(config), &dial.host, stream).await?;
                Ok(Link::Tls(Box::new(stream)))
            }
            None => Ok(Link::Plain(stream)),
        }
    }
}

/// What one new connection needs to reach the target.
struct Dial {
    host: String,
    port: u16,
    proxy: Option<Proxy>,
    tls: Option<std::sync::Arc<ClientConfig>>,
}

/// The form of the request line.
enum RequestForm {
    /// The path and query only, sent directly or through a tunnel.
    Origin,
    /// The full URL, sent to a proxy. The authorization of the proxy goes with it.
    Absolute(Option<HeaderValue>),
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
}

/// Builds the `hyper` request: the request line, the checked headers, and the body length.
/// `Host` comes from the URL when the caller has none.
fn build_request(
    checked: &HttpRequest,
    host: &str,
    body: UploadBody,
    form: RequestForm,
) -> Result<Request<UploadBody>, CoreError> {
    let url = &checked.url;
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
    let mut builder = Request::builder().method(checked.method.clone()).uri(uri);
    let mut has_host = false;
    for header in &checked.headers {
        has_host |= header.name == header::HOST;
        builder = builder.header(header.name.clone(), header.value.clone());
    }
    if let RequestForm::Absolute(Some(authorization)) = &form {
        builder = builder.header(header::PROXY_AUTHORIZATION, authorization.clone());
    }
    let length = checked.body.length();
    if length > 0
        || checked.method == Method::POST
        || checked.method == Method::PUT
        || checked.method == Method::PATCH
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
