//! Test support: a loopback mock server and helpers that build requests.
//!
//! Each test binary uses a different part of this module, so unused items are allowed.

#![allow(dead_code, reason = "each test binary uses a different part")]

use std::convert::Infallible;
use std::future::Future;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use apiman_core::error::CoreError;
use apiman_core::protocol::{ExecutionContext, ProtocolExecutor, ProtocolKind};
use apiman_core::request::{CertificateFiles, ClientCertificate, Header, RequestModel};
use apiman_core::response::{DEFAULT_RAM_LIMIT, ResponseModel};
use apiman_core::yaml::Node;
use apiman_core::yaml::parse::parse;
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response};
use hyper_util::rt::TokioIo;
use rustls::pki_types::CertificateDer;
use tokio::net::{TcpListener, TcpStream};
use tokio_rustls::TlsAcceptor;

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
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    serve_http(listener, handler, None).await
}

/// Starts an HTTPS server. It answers with `pki`'s server certificate. When `client_roots` is
/// set, the server also requires a client certificate that one of those roots signed (mTLS).
pub async fn start_tls<F>(
    pki: &Pki,
    client_roots: Option<Vec<CertificateDer<'static>>>,
    handler: F,
) -> Mock
where
    F: Fn(&Recorded) -> Canned + Send + Sync + 'static,
{
    let config = pki.server_config(client_roots);
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    serve_http(listener, handler, Some(TlsAcceptor::from(Arc::new(config)))).await
}

/// Starts an HTTPS server on the IPv6 loopback address. The server certificate names `::1`.
pub async fn start_tls_ipv6<F>(pki: &Pki, handler: F) -> Mock
where
    F: Fn(&Recorded) -> Canned + Send + Sync + 'static,
{
    let config = pki.server_config(None);
    let listener = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).await.unwrap();
    serve_http(listener, handler, Some(TlsAcceptor::from(Arc::new(config)))).await
}

async fn serve_http<F>(listener: TcpListener, handler: F, acceptor: Option<TlsAcceptor>) -> Mock
where
    F: Fn(&Recorded) -> Canned + Send + Sync + 'static,
{
    let handler = Arc::new(handler);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let connections = Arc::new(AtomicUsize::new(0));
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
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let service = service_fn(move |request| {
                    let handler = Arc::clone(&handler);
                    let recorded = Arc::clone(&recorded);
                    async move {
                        Ok::<_, Infallible>(answer(request, handler.as_ref(), &recorded).await)
                    }
                });
                match acceptor {
                    None => {
                        let _ = http1::Builder::new()
                            .serve_connection(TokioIo::new(stream), service)
                            .await;
                    }
                    Some(acceptor) => {
                        // A failed handshake ends the connection without a response.
                        let Ok(tls) = acceptor.accept(stream).await else {
                            return;
                        };
                        let _ = http1::Builder::new()
                            .serve_connection(TokioIo::new(tls), service)
                            .await;
                    }
                }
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

/// Test certificates. The server certificate is its own trust anchor, so a test writes it as
/// the CA file. The client certificate is for mTLS tests.
pub struct Pki {
    pub server: rcgen::CertifiedKey<rcgen::KeyPair>,
    pub client: rcgen::CertifiedKey<rcgen::KeyPair>,
    /// A second server certificate, which no test trusts unless it writes it.
    pub other: rcgen::CertifiedKey<rcgen::KeyPair>,
}

impl Pki {
    pub fn new() -> Self {
        Self {
            server: rcgen::generate_simple_self_signed(vec![
                "localhost".to_owned(),
                "127.0.0.1".to_owned(),
                "::1".to_owned(),
            ])
            .unwrap(),
            client: rcgen::generate_simple_self_signed(vec!["client.test".to_owned()]).unwrap(),
            other: rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap(),
        }
    }

    /// Writes `server.pem`, `client.pem`, `client.key`, and `other.pem` into `dir`.
    pub fn write(&self, dir: &Path) {
        std::fs::write(dir.join("server.pem"), self.server.cert.pem()).unwrap();
        std::fs::write(dir.join("client.pem"), self.client.cert.pem()).unwrap();
        std::fs::write(
            dir.join("client.key"),
            self.client.signing_key.serialize_pem(),
        )
        .unwrap();
        std::fs::write(dir.join("other.pem"), self.other.cert.pem()).unwrap();
    }

    /// The server configuration. It needs no client certificate unless `client_roots` is set.
    pub fn server_config(
        &self,
        client_roots: Option<Vec<CertificateDer<'static>>>,
    ) -> rustls::ServerConfig {
        use rustls::pki_types::PrivatePkcs8KeyDer;
        use rustls::server::WebPkiClientVerifier;
        // The deprecation concerns post-quantum key exchange, which these tests do not use.
        #[expect(deprecated, reason = "the ring provider has no post-quantum groups")]
        let builder = rustls::ServerConfig::builder();
        let certificate = self.server.cert.der().clone();
        let key = PrivatePkcs8KeyDer::from(self.server.signing_key.serialize_der());
        let chain = vec![certificate];
        match client_roots {
            None => builder
                .with_no_client_auth()
                .with_single_cert(chain, key.into())
                .unwrap(),
            Some(roots) => {
                let mut store = rustls::RootCertStore::empty();
                for root in roots {
                    store.add(root).unwrap();
                }
                // The deprecation concerns post-quantum key exchange, which these tests do not use.
                #[expect(deprecated, reason = "the ring provider has no post-quantum groups")]
                let verifier = WebPkiClientVerifier::builder(Arc::new(store))
                    .build()
                    .unwrap();
                builder
                    .with_client_cert_verifier(verifier)
                    .with_single_cert(chain, key.into())
                    .unwrap()
            }
        }
    }

    /// The client certificate as a trust anchor, for `start_tls`.
    pub fn client_root(&self) -> CertificateDer<'static> {
        self.client.cert.der().clone()
    }
}

impl Default for Pki {
    fn default() -> Self {
        Self::new()
    }
}

/// A proxy that records each request head. It answers `CONNECT` with a tunnel to the named
/// target, and it answers an absolute-form request itself. With `required_auth` set, it refuses
/// any request whose `Proxy-Authorization` header differs.
pub struct ProxyMock {
    pub address: SocketAddr,
    /// The request heads, in order. Each head ends with the blank line.
    pub heads: Arc<Mutex<Vec<String>>>,
}

impl ProxyMock {
    /// The request heads received so far.
    pub fn received(&self) -> Vec<String> {
        self.heads.lock().unwrap().clone()
    }
}

/// Starts a recording proxy on loopback.
pub async fn start_proxy(required_auth: Option<&'static str>) -> ProxyMock {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let address = listener.local_addr().unwrap();
    let heads = Arc::new(Mutex::new(Vec::new()));
    let recorded = Arc::clone(&heads);
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(proxy_connection(
                stream,
                required_auth,
                Arc::clone(&recorded),
            ));
        }
    });
    ProxyMock { address, heads }
}

async fn read_head(stream: &mut TcpStream) -> Option<String> {
    use tokio::io::AsyncReadExt;
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0_u8; 1];
        if stream.read(&mut byte).await.ok()? == 0 {
            return None;
        }
        head.push(byte[0]);
    }
    String::from_utf8(head).ok()
}

async fn proxy_connection(
    mut client: TcpStream,
    required_auth: Option<&'static str>,
    heads: Arc<Mutex<Vec<String>>>,
) {
    use tokio::io::AsyncWriteExt;
    let Some(head) = read_head(&mut client).await else {
        return;
    };
    heads.lock().unwrap().push(head.clone());
    if let Some(expected) = required_auth {
        // Header names are case-insensitive, and hyper sends them in lowercase.
        let presented = head.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("proxy-authorization")
                .then(|| value.trim_start())
        });
        if presented != Some(expected) {
            let _ = client
                .write_all(
                    b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\n\r\n",
                )
                .await;
            return;
        }
    }
    let first = head.lines().next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    if parts.next() == Some("CONNECT") {
        let target = parts.next().unwrap_or_default().to_owned();
        let Ok(mut upstream) = TcpStream::connect(target.as_str()).await else {
            let _ = client
                .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n")
                .await;
            return;
        };
        if client
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\n")
            .await
            .is_err()
        {
            return;
        }
        let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
    } else {
        let body = "proxied";
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = client.write_all(answer.as_bytes()).await;
    }
}

/// The environment variable that marks a child process started by `run_in_child`.
pub const CHILD_VAR: &str = "APIMAN_TEST_CHILD";

/// True in a child process started by `run_in_child`.
pub fn is_child() -> bool {
    std::env::var_os(CHILD_VAR).is_some()
}

/// Runs the named test of this test binary in a child process with extra environment
/// variables, and asserts that it passes. A test that needs its own environment calls this
/// first, and then returns if the process is the parent. Child processes set the variables
/// without `set_var`, which is unsafe in edition 2024.
pub fn run_in_child(test: &str, env: &[(&str, &str)]) {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .arg(test)
        .arg("--exact")
        .arg("--test-threads=1")
        .env(CHILD_VAR, "1")
        .envs(env.iter().copied())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "child test {test} failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Writes the server key of `Pki` in PKCS#8 PEM, next to `server.pem`, so that another process
/// can serve the same certificate.
impl Pki {
    pub fn write_server_key(&self, dir: &Path) {
        std::fs::write(
            dir.join("server.key"),
            self.server.signing_key.serialize_pem(),
        )
        .unwrap();
    }
}

/// Starts an HTTPS server from `server.pem` and `server.key` in `dir`. A child process uses it
/// when its own certificate store must hold the server certificate.
pub async fn start_tls_from_dir<F>(dir: &Path, handler: F) -> Mock
where
    F: Fn(&Recorded) -> Canned + Send + Sync + 'static,
{
    use rustls::pki_types::PrivateKeyDer;
    use rustls::pki_types::pem::PemObject;
    let chain = CertificateDer::pem_file_iter(dir.join("server.pem"))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let key = PrivateKeyDer::from_pem_file(dir.join("server.key")).unwrap();
    // The deprecation concerns post-quantum key exchange, which these tests do not use.
    #[expect(deprecated, reason = "the ring provider has no post-quantum groups")]
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    serve_http(listener, handler, Some(TlsAcceptor::from(Arc::new(config)))).await
}

/// Runs one request with a collection root, so that relative file paths start there.
pub async fn send_in_collection(
    executor: &impl ProtocolExecutor,
    request: &RequestModel,
    root: &Path,
) -> Result<ResponseModel, CoreError> {
    executor.execute(request, &context(Some(root))).await
}

/// Runs `setup` on a background thread with its own runtime, and returns the value it makes.
/// The runtime keeps running after that, so servers that `setup` starts stay up while the
/// calling test blocks, for example while it waits for a child process.
pub fn keep_alive<T, Fut>(setup: impl FnOnce() -> Fut + Send + 'static) -> T
where
    T: Send + 'static,
    Fut: Future<Output = T>,
{
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let value = setup().await;
            let _ = sender.send(value);
            std::future::pending::<()>().await;
        });
    });
    receiver.recv().unwrap()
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
    // The system proxy is off unless a test turns it on, so that the environment of the
    // machine cannot change the result.
    request.options.use_system_proxy = false;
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
    if let Some(list) = node.get("client_certificates").and_then(Node::as_sequence) {
        options.client_certificates = list.iter().map(client_certificate).collect();
    }
}

/// Reads one client certificate: `domain`, `passphrase`, and either `certificate` with
/// `private_key`, or `pkcs12`.
fn client_certificate(node: &Node) -> ClientCertificate {
    let text = |key: &str| node.get(key).and_then(Node::as_str).map(str::to_owned);
    let files = match (text("pkcs12"), text("certificate"), text("private_key")) {
        (Some(file), _, _) => CertificateFiles::Pkcs12 { file: file.into() },
        (None, Some(certificate), Some(private_key)) => CertificateFiles::Pem {
            certificate: certificate.into(),
            private_key: private_key.into(),
        },
        _ => panic!("a client certificate needs pkcs12, or certificate and private_key"),
    };
    ClientCertificate {
        domain: text("domain").unwrap_or_default(),
        passphrase: text("passphrase"),
        files,
    }
}

/// The execution context of a run without a collection, or with the given collection root.
pub fn context(collection_root: Option<&Path>) -> ExecutionContext {
    ExecutionContext {
        ram_limit: DEFAULT_RAM_LIMIT,
        temp_dir: None,
        collection_root: collection_root.map(Path::to_path_buf),
        body_limit: None,
    }
}

/// Runs one request through an executor, without a collection.
pub async fn send(
    executor: &impl ProtocolExecutor,
    request: &RequestModel,
) -> Result<ResponseModel, CoreError> {
    executor.execute(request, &context(None)).await
}
