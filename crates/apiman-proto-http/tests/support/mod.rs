//! Test support: a loopback mock server and helpers that build requests.
//!
//! Each test binary uses a different part of this module, so unused items are allowed.

#![allow(dead_code, reason = "each test binary uses a different part")]

use std::convert::Infallible;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use apiman_core::error::CoreError;
use apiman_core::protocol::{ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::{Header, RequestModel};
use apiman_core::response::{DEFAULT_RAM_LIMIT, ResponseModel};
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};

/// One request that the mock server received.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub method: String,
    /// The path and the query, as sent.
    pub target: String,
    /// Lowercase names and text values, in the received order.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Recorded {
    /// The first value of a header, if present.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

/// A scripted response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canned {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Canned {
    /// A response with a status and a body and no headers.
    pub fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: body.into(),
        }
    }
}

/// A loopback server. Dropping the test runtime stops it.
pub struct Mock {
    pub address: SocketAddr,
    requests: Arc<Mutex<Vec<Recorded>>>,
    connections: Arc<AtomicUsize>,
}

impl Mock {
    /// The URL of a path on this server.
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.address)
    }

    /// The requests received so far, in order.
    pub fn requests(&self) -> Vec<Recorded> {
        self.requests.lock().unwrap().clone()
    }

    /// The number of TCP connections accepted so far.
    pub fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

/// Starts a server that records each request and answers with `handler`.
pub async fn start<F>(handler: F) -> Mock
where
    F: Fn(&Recorded) -> Canned + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let connections = Arc::new(AtomicUsize::new(0));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let (recorded, counted) = (Arc::clone(&requests), Arc::clone(&connections));
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            counted.fetch_add(1, Ordering::SeqCst);
            let handler = Arc::clone(&handler);
            let recorded = Arc::clone(&recorded);
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let handler = Arc::clone(&handler);
                    let recorded = Arc::clone(&recorded);
                    async move {
                        Ok::<_, Infallible>(answer(request, handler.as_ref(), &recorded).await)
                    }
                });
                let _ = http1::Builder::new()
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
            });
        }
    });
    Mock {
        address,
        requests,
        connections,
    }
}

async fn answer<F>(
    request: Request<hyper::body::Incoming>,
    handler: &F,
    recorded: &Mutex<Vec<Recorded>>,
) -> Response<Full<Bytes>>
where
    F: Fn(&Recorded) -> Canned,
{
    let (parts, body) = request.into_parts();
    let body = body
        .collect()
        .await
        .map(|collected| collected.to_bytes())
        .unwrap_or_default();
    let target = parts.uri.path_and_query().map_or_else(
        || parts.uri.path().to_owned(),
        |value| value.as_str().to_owned(),
    );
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
    let record = Recorded {
        method: parts.method.as_str().to_owned(),
        target,
        headers,
        body: body.to_vec(),
    };
    let canned = handler(&record);
    recorded.lock().unwrap().push(record);
    let mut response = Response::builder().status(canned.status);
    for (name, value) in &canned.headers {
        response = response.header(name, value);
    }
    response.body(Full::new(Bytes::from(canned.body))).unwrap()
}

/// Starts a server that hands each raw TCP connection to `script`. Use it for damaged, slow,
/// or partial responses.
pub async fn start_raw<F, Fut>(script: F) -> Mock
where
    F: Fn(TcpStream) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = ()> + Send + 'static,
{
    let script = Arc::new(script);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let connections = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&connections);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            counted.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(script(stream));
        }
    });
    Mock {
        address,
        requests: Arc::new(Mutex::new(Vec::new())),
        connections,
    }
}

/// Runs a future on a single-thread runtime with I/O and timers.
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

/// Builds a request from YAML text.
///
/// The top-level `headers` list becomes the caller headers. The `options` mapping sets the
/// request options: `timeout_ms`, `max_redirects`, `use_cookie_jar`, `use_system_proxy`,
/// `use_default_trust_store`, `allow_insecure_tls`, and `ca_path`. The rest is the payload.
pub fn request(text: &str) -> RequestModel {
    let root = parse(text, Path::new("request.yml")).unwrap().node;
    let mut request = RequestModel::new("test", ProtocolKind::HTTP);
    let mut payload = Node::mapping();
    for (key, value) in root.as_mapping().unwrap_or_default() {
        match key.as_str() {
            "headers" => request.headers = headers(value),
            "options" => apply_options(&mut request, value),
            _ => {
                payload.insert_ordered(key, value.clone(), &[]);
            }
        }
    }
    request.payload = payload;
    request
}

fn headers(node: &Node) -> Vec<Header> {
    node.as_sequence()
        .unwrap_or_default()
        .iter()
        .map(|entry| Header {
            name: entry
                .get("name")
                .and_then(Node::as_str)
                .unwrap_or_default()
                .to_owned(),
            value: entry
                .get("value")
                .and_then(Node::as_str)
                .unwrap_or_default()
                .to_owned(),
            disabled: entry
                .get("disabled")
                .and_then(Node::as_bool)
                .unwrap_or(false),
        })
        .collect()
}

fn apply_options(request: &mut RequestModel, node: &Node) {
    let options = &mut request.options;
    if let Some(ms) = node.get("timeout_ms").and_then(Node::as_i64) {
        options.timeout = Some(std::time::Duration::from_millis(ms as u64));
    }
    if let Some(limit) = node.get("max_redirects").and_then(Node::as_i64) {
        options.max_redirects = limit as u32;
    }
    if let Some(flag) = node.get("use_cookie_jar").and_then(Node::as_bool) {
        options.use_cookie_jar = flag;
    }
    if let Some(flag) = node.get("use_system_proxy").and_then(Node::as_bool) {
        options.use_system_proxy = flag;
    }
    if let Some(flag) = node.get("use_default_trust_store").and_then(Node::as_bool) {
        options.use_default_trust_store = flag;
    }
    if let Some(flag) = node.get("allow_insecure_tls").and_then(Node::as_bool) {
        options.allow_insecure_tls = flag;
    }
    if let Some(path) = node.get("ca_path").and_then(Node::as_str) {
        options.ca_path = Some(path.into());
    }
}

/// The execution context of a run without a collection, or with the given collection root.
pub fn context(collection_root: Option<&Path>) -> ExecutionContext {
    ExecutionContext {
        ram_limit: DEFAULT_RAM_LIMIT,
        temp_dir: None,
        collection_root: collection_root.map(Path::to_path_buf),
    }
}

/// Runs one request through an executor, without a collection.
pub async fn send(
    executor: &impl ProtocolExecutor,
    request: &RequestModel,
) -> Result<ResponseModel, CoreError> {
    executor.execute(request, &context(None)).await
}
