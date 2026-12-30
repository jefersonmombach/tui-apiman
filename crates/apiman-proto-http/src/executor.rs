//! The executor: deadline, connection use, and response handling.
//!
//! This version sends plain HTTP requests. Redirects, cookies, TLS, and proxies are added by
//! later steps of the plan.

use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use apiman_core::error::CoreError;
use apiman_core::protocol::{BoxFuture, ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::RequestModel;
use apiman_core::response::{ResponseBodyWriter, ResponseModel};
use hyper::body::Body as _;
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request};
use tokio::net::TcpStream;

use crate::body::UploadBody;
use crate::connect::{Resolver, SystemResolver, tcp_connect};
use crate::error;
use crate::files::FileScope;
use crate::payload::{DEFAULT_TIMEOUT, HttpRequest};
use crate::pool::{self, DriveFailure, IdleConnection, Pool, Route, drive};
use crate::target;

/// Sends HTTP requests. Create one executor for each run that needs its own connections.
pub struct HttpExecutor {
    /// Files outside the collection that the caller permits.
    permitted_paths: Vec<PathBuf>,
    /// Idle connections. The lock is never held across an await point.
    pool: Mutex<Pool<TcpStream>>,
    resolver: Box<dyn Resolver>,
}

impl HttpExecutor {
    /// Permits no path outside the collection.
    pub fn new() -> Self {
        Self::with_permitted_paths(std::iter::empty())
    }

    /// Also permits the given files and directories.
    pub fn with_permitted_paths(paths: impl IntoIterator<Item = PathBuf>) -> Self {
        Self {
            permitted_paths: paths.into_iter().collect(),
            pool: Mutex::new(Pool::default()),
            resolver: Box::new(SystemResolver),
        }
    }

    /// Uses another resolver. Only the unit tests of this module need it.
    #[cfg(test)]
    fn with_resolver(resolver: Box<dyn Resolver>) -> Self {
        Self {
            permitted_paths: Vec::new(),
            pool: Mutex::new(Pool::default()),
            resolver,
        }
    }

    fn idle(&self) -> MutexGuard<'_, Pool<TcpStream>> {
        self.pool.lock().unwrap_or_else(PoisonError::into_inner)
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
            self.exchange(&checked, context).await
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
        context: &ExecutionContext,
    ) -> Result<ResponseModel, CoreError> {
        let url = &checked.url;
        let host = target::host_of(url).to_owned();
        if url.scheme() == "https" {
            // TLS arrives in a later step. No HTTPS request goes out as plain text.
            return Err(error::tls(&host));
        }
        let port = target::port_of(url);
        let route = Route {
            origin: (url.scheme().to_owned(), host.clone(), port),
            proxy: None,
        };
        let started = Instant::now();
        let mut connection = self.checkout(route, &host, port).await?;
        let body = checked.body.stream();
        let upload_finished = body.finished_flag();
        let request = build_request(checked, &host, body)?;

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

    /// Takes an idle connection of the route, or opens a new one. A reused connection that is
    /// not ready is discarded.
    async fn checkout(
        &self,
        route: Route,
        host: &str,
        port: u16,
    ) -> Result<IdleConnection<TcpStream>, CoreError> {
        let idle = self.idle().take(&route, Instant::now());
        if let Some(mut connection) = idle {
            let ready = drive(&mut connection.driver, connection.sender.ready()).await;
            if matches!(ready, Ok(Ok(()))) {
                return Ok(connection);
            }
        }
        let stream = tcp_connect(self.resolver.as_ref(), host, port).await?;
        let (sender, driver) = pool::open(stream)
            .await
            .map_err(|error| hyper_error(error, host))?;
        Ok(IdleConnection {
            route,
            sender,
            driver,
            last_used: Instant::now(),
        })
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
}

/// Builds the `hyper` request: the origin form of the target, the checked headers, and the
/// body length. `Host` comes from the URL when the caller has none.
fn build_request(
    checked: &HttpRequest,
    host: &str,
    body: UploadBody,
) -> Result<Request<UploadBody>, CoreError> {
    let url = &checked.url;
    let mut target_text = url.path().to_owned();
    if let Some(query) = url.query() {
        target_text.push('?');
        target_text.push_str(query);
    }
    let uri = target_text
        .parse::<hyper::Uri>()
        .map_err(|_| error::invalid_url())?;
    let mut builder = Request::builder().method(checked.method.clone()).uri(uri);
    let mut has_host = false;
    for header in &checked.headers {
        has_host |= header.name == header::HOST;
        builder = builder.header(header.name.clone(), header.value.clone());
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
